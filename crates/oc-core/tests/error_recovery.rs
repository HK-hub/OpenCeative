//! 错误恢复集成测试：输出截断、过载 fallback、流中断与工具失败环。

mod common;

use std::sync::Arc;

use common::harness_support::tool_response;
use common::{setup_session, temp_root};
use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS, KEY_RECOVERY_FALLBACK_MODELS,
    KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS, KEY_RECOVERY_MAX_STREAM_RETRIES,
};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, ChatResponse, HarnessError, HarnessSettings,
    HookRegistry, InMemoryToolRegistry, MockProvider, ProviderError, RulePolicyEvaluator,
    StateMachineAgentLoop, default_code_rules,
};
use oc_core::{Repositories, RuntimeConfig};
use oc_protocol::{ApprovalDecision, EventKind, TurnResultStatus, tools};

fn driver(
    repositories: &Repositories,
    provider: Arc<MockProvider>,
    settings: HarnessSettings,
) -> StateMachineAgentLoop {
    let provider: Arc<dyn ChatProvider> = provider;
    StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks: Arc::new(HookRegistry::empty()),
    })
}

fn truncated(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        finish_reason: Some("max_tokens".to_owned()),
        ..ChatResponse::default()
    }
}

fn completed(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        finish_reason: Some("stop".to_owned()),
        ..ChatResponse::default()
    }
}

#[tokio::test]
async fn max_output_tokens_escalates_without_persisting_truncated_output() {
    let root = temp_root("oc-recovery-max-tokens");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        truncated("partial"),
        completed("完成"),
    ]));
    let driver = driver(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "请回答".to_owned(), rx)
        .await
        .expect("恢复后应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].max_output_tokens, None);
    assert_eq!(
        requests[1].max_output_tokens,
        Some(oc_core::harness::DEFAULT_ESCALATED_MAX_OUTPUT_TOKENS)
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(
        messages.iter().all(|message| message.content != "partial"),
        "首次升级不应把截断输出写入历史"
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::RecoveryAttempted
            && event.payload["reason"] == "max_output_tokens_escalate"
    }));
}

#[tokio::test]
async fn max_output_tokens_continuation_persists_partial_and_prompt() {
    let root = temp_root("oc-recovery-continuation");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        truncated("partial-1"),
        truncated("partial-2"),
        completed("final"),
    ]));
    let driver = driver(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "请继续".to_owned(), rx)
        .await
        .expect("续写后应完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[2].messages.iter().any(|message| {
        message.role == oc_core::harness::ChatRole::Assistant
            && message.content.as_deref() == Some("partial-2")
    }));
    assert!(requests[2].messages.iter().any(|message| {
        message.role == oc_core::harness::ChatRole::User
            && message
                .content
                .as_deref()
                .is_some_and(|content| content.contains("Output token limit hit"))
    }));
    assert!(requests[1].max_output_tokens.is_some());
    assert!(requests[2].max_output_tokens.is_some());
}

#[tokio::test]
async fn overloaded_provider_switches_to_fallback_model() {
    let root = temp_root("oc-recovery-fallback");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![]));
    provider.push_error(ProviderError::Overloaded {
        retry_after_ms: None,
        attempts: 3,
    });
    provider.push_response(completed("fallback done"));
    let settings = HarnessSettings {
        recovery: oc_core::harness::RecoverySettings {
            fallback_models: vec!["fallback-model".to_owned()],
            ..Default::default()
        },
        ..HarnessSettings::default()
    };
    let driver = driver(&repositories, Arc::clone(&provider), settings);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "过载测试".to_owned(), rx)
        .await
        .expect("fallback 后应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].model, HarnessSettings::default().default_model);
    assert_eq!(requests[1].model, "fallback-model");
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::RecoveryAttempted
            && event.payload["reason"] == "overload_fallback"
            && event.payload["model"] == "fallback-model"
    }));
}

#[tokio::test]
async fn stream_abort_retries_before_succeeding() {
    let root = temp_root("oc-recovery-stream");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![]));
    provider.push_error(ProviderError::StreamAborted("cut".to_owned()));
    provider.push_response(completed("retried"));
    let settings = HarnessSettings {
        recovery: oc_core::harness::RecoverySettings {
            max_stream_retries: 1,
            retry_base_delay_ms: 50,
            retry_max_delay_ms: 100,
            ..Default::default()
        },
        ..HarnessSettings::default()
    };
    let driver = driver(&repositories, Arc::clone(&provider), settings);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "流中断测试".to_owned(), rx)
        .await
        .expect("流恢复后应完成");
    assert_eq!(provider.recorded_requests().len(), 2);
}

#[tokio::test]
async fn repeated_same_tool_failure_stops_turn() {
    let root = temp_root("oc-recovery-tool-loop");
    let (repositories, session_id) = setup_session(&root).await;
    let call = || tool_response("same_call", tools::READ_FILE, r#"{"path":"missing.txt"}"#);
    let provider = Arc::new(MockProvider::new(vec![call(), call(), call()]));
    let settings = HarnessSettings {
        recovery: oc_core::harness::RecoverySettings {
            tool_failure_threshold: 3,
            ..Default::default()
        },
        ..HarnessSettings::default()
    };
    let driver = driver(&repositories, Arc::clone(&provider), settings);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "工具失败测试".to_owned(), rx)
        .await
        .expect_err("相同工具参数重复失败必须终止");
    assert!(matches!(
        error,
        HarnessError::ToolFailureLoop { attempts: 3, .. }
    ));
}

#[tokio::test]
async fn recovery_settings_resolve_from_config_center() {
    let root = temp_root("oc-recovery-config");
    let (repositories, _session_id) = setup_session(&root).await;
    let configs = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let defaults = RuntimeConfig::resolve(&configs, &EffectiveScope::default())
        .await
        .expect("默认恢复配置可解析");
    assert_eq!(
        defaults.settings.recovery.escalated_max_output_tokens,
        64_000
    );
    assert_eq!(defaults.settings.recovery.max_output_continuations, 3);
    assert!(defaults.settings.recovery.fallback_models.is_empty());

    for (key, value) in [
        (
            KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS,
            serde_json::json!(32000),
        ),
        (KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS, serde_json::json!(1)),
        (
            KEY_RECOVERY_FALLBACK_MODELS,
            serde_json::json!(["fallback", "fallback-2"]),
        ),
        (KEY_RECOVERY_MAX_STREAM_RETRIES, serde_json::json!(4)),
    ] {
        configs
            .set(ConfigWrite {
                config_key: key.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: "recovery-test".to_owned(),
                reason: None,
            })
            .await
            .expect("写入恢复配置");
    }
    let overridden = RuntimeConfig::resolve(&configs, &EffectiveScope::default())
        .await
        .expect("覆盖后恢复配置可解析");
    assert_eq!(
        overridden.settings.recovery.escalated_max_output_tokens,
        32_000
    );
    assert_eq!(overridden.settings.recovery.max_output_continuations, 1);
    assert_eq!(
        overridden.settings.recovery.fallback_models,
        vec!["fallback".to_owned(), "fallback-2".to_owned()]
    );
    assert_eq!(overridden.settings.recovery.max_stream_retries, 4);
}

#[test]
fn recovery_settings_seed_is_valid() {
    let settings = HarnessSettings::default();
    settings.validate().expect("默认恢复设置必须合法");
    assert_eq!(settings.recovery.tool_failure_threshold, 3);
}
