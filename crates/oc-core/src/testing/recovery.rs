//! 错误恢复白盒测试：分类、策略、状态与重试延迟。

use crate::harness::error::HarnessError;
use crate::harness::provider::{ProviderError, ProviderErrorKind};
use crate::harness::recovery::{
    DefaultFailureClassifier, DefaultRecoveryPolicy, FailureClassifier, FailureKind,
    RecoveryAction, RecoveryInput, RecoveryPolicy, RecoveryReason, RecoverySettings, RecoveryState,
    retry_delay_ms,
};

#[test]
fn classifier_maps_provider_failures_and_finish_reasons() {
    let classifier = DefaultFailureClassifier;
    assert_eq!(
        classifier.classify_error(&HarnessError::Provider(ProviderError::RateLimited {
            retry_after_ms: Some(100),
        })),
        FailureKind::RateLimited
    );
    assert_eq!(
        classifier.classify_error(&HarnessError::Provider(ProviderError::Overloaded {
            retry_after_ms: None,
            attempts: 3,
        })),
        FailureKind::Overloaded
    );
    assert_eq!(
        classifier.classify_error(&HarnessError::Provider(ProviderError::StreamAborted(
            "cut".to_owned()
        ))),
        FailureKind::StreamAborted
    );
    assert_eq!(
        classifier.classify_finish_reason(Some("max_tokens")),
        Some(FailureKind::MaxOutputTokens)
    );
    assert_eq!(
        classifier.classify_finish_reason(Some("content_filter")),
        Some(FailureKind::ContentBlocked)
    );
    assert_eq!(classifier.classify_finish_reason(Some("stop")), None);
}

#[test]
fn max_output_policy_escalates_then_continues_then_fails() {
    let policy = DefaultRecoveryPolicy;
    let settings = RecoverySettings::default();
    let mut state = RecoveryState::new("primary");
    let first = policy.decide(RecoveryInput {
        failure: FailureKind::MaxOutputTokens,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: Some("max_tokens"),
        allow_model_fallback: true,
    });
    assert_eq!(first.reason, RecoveryReason::MaxOutputTokensEscalate);
    assert!(matches!(
        first.action,
        RecoveryAction::EscalateMaxOutputTokens { .. }
    ));

    state.record_escalation(settings.escalated_max_output_tokens);
    let second = policy.decide(RecoveryInput {
        failure: FailureKind::MaxOutputTokens,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: Some("max_tokens"),
        allow_model_fallback: true,
    });
    assert_eq!(second.reason, RecoveryReason::MaxOutputTokensContinue);
    state.record_continuation();
    state.record_continuation();
    state.record_continuation();
    let exhausted = policy.decide(RecoveryInput {
        failure: FailureKind::MaxOutputTokens,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: Some("max_tokens"),
        allow_model_fallback: true,
    });
    assert_eq!(exhausted.action, RecoveryAction::Fail);
}

#[test]
fn overload_policy_switches_model_only_after_threshold() {
    let policy = DefaultRecoveryPolicy;
    let settings = RecoverySettings {
        fallback_models: vec!["fallback".to_owned()],
        overload_fallback_threshold: 3,
        ..RecoverySettings::default()
    };
    let state = RecoveryState::new("primary");
    let below = policy.decide(RecoveryInput {
        failure: FailureKind::Overloaded,
        state: &state,
        settings: &settings,
        provider_attempts: 2,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert_eq!(below.action, RecoveryAction::Fail);
    let at = policy.decide(RecoveryInput {
        failure: FailureKind::Overloaded,
        state: &state,
        settings: &settings,
        provider_attempts: 3,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert_eq!(
        at.action,
        RecoveryAction::SwitchModel {
            model: "fallback".to_owned()
        }
    );
}

#[test]
fn fallback_chain_advances_without_repeating_models() {
    let policy = DefaultRecoveryPolicy;
    let settings = RecoverySettings {
        fallback_models: vec![
            "primary".to_owned(),
            "fallback-1".to_owned(),
            "fallback-2".to_owned(),
        ],
        overload_fallback_threshold: 1,
        ..RecoverySettings::default()
    };
    let mut state = RecoveryState::new("primary");
    let first = policy.decide(RecoveryInput {
        failure: FailureKind::Overloaded,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert_eq!(
        first.action,
        RecoveryAction::SwitchModel {
            model: "fallback-1".to_owned()
        }
    );
    state.switch_model("fallback-1");
    let second = policy.decide(RecoveryInput {
        failure: FailureKind::Overloaded,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert_eq!(
        second.action,
        RecoveryAction::SwitchModel {
            model: "fallback-2".to_owned()
        }
    );
    state.switch_model("fallback-2");
    let exhausted = policy.decide(RecoveryInput {
        failure: FailureKind::Overloaded,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert_eq!(exhausted.action, RecoveryAction::Fail);
}

#[test]
fn stream_retry_and_tool_failure_state_are_bounded() {
    let policy = DefaultRecoveryPolicy;
    let settings = RecoverySettings {
        max_stream_retries: 1,
        ..RecoverySettings::default()
    };
    let mut state = RecoveryState::new("primary");
    let retry = policy.decide(RecoveryInput {
        failure: FailureKind::StreamAborted,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert!(matches!(retry.action, RecoveryAction::RetryStream { .. }));
    state.record_stream_retry();
    let exhausted = policy.decide(RecoveryInput {
        failure: FailureKind::StreamAborted,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert_eq!(exhausted.action, RecoveryAction::Fail);

    assert_eq!(state.record_tool_failure("read:abc"), 1);
    assert_eq!(state.record_tool_failure("read:abc"), 2);
    state.clear_tool_failure("read:abc");
    assert_eq!(state.record_tool_failure("read:abc"), 1);
}

#[test]
fn retry_delay_is_capped_and_jittered_deterministically() {
    let settings = RecoverySettings {
        retry_base_delay_ms: 500,
        retry_max_delay_ms: 1_000,
        ..RecoverySettings::default()
    };
    let first = retry_delay_ms(&settings, 1);
    let second = retry_delay_ms(&settings, 2);
    assert!((500..=625).contains(&first));
    assert_eq!(second, 1_000);
    assert!(retry_delay_ms(&settings, 32) <= 1_000);
}

#[test]
fn disabled_recovery_fails_without_action() {
    let policy = DefaultRecoveryPolicy;
    let settings = RecoverySettings {
        enabled: false,
        fallback_models: vec!["fallback".to_owned()],
        ..RecoverySettings::default()
    };
    let state = RecoveryState::new("primary");
    let decision = policy.decide(RecoveryInput {
        failure: FailureKind::MaxOutputTokens,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: Some("length"),
        allow_model_fallback: true,
    });
    assert_eq!(decision.action, RecoveryAction::Fail);
}

#[test]
fn provider_error_kinds_include_recovery_categories() {
    assert_eq!(
        ProviderError::Overloaded {
            retry_after_ms: None,
            attempts: 1,
        }
        .kind(),
        ProviderErrorKind::Overloaded
    );
    assert_eq!(
        ProviderError::Timeout("timeout".to_owned()).kind(),
        ProviderErrorKind::Timeout
    );
    assert_eq!(
        ProviderError::StreamAborted("cut".to_owned()).kind(),
        ProviderErrorKind::StreamAborted
    );
}
