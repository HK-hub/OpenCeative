//! 默认恢复策略：先升级/续写，再压缩，最后 fallback 或失败。

use super::ports::{RecoveryInput, RecoveryPolicy};
use super::settings::RecoverySettings;
use super::types::{
    CONTINUATION_PROMPT, EMPTY_RESPONSE_PROMPT, FailureKind, RecoveryAction, RecoveryDecision,
    RecoveryReason,
};

const MAX_BACKOFF_SHIFT: u32 = 16;
const JITTER_DIVISOR: u64 = 4;

/// 默认恢复策略。
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultRecoveryPolicy;

impl RecoveryPolicy for DefaultRecoveryPolicy {
    fn decide(&self, input: RecoveryInput<'_>) -> RecoveryDecision {
        let settings = input.settings;
        if !settings.enabled {
            return fail(input.failure);
        }
        match input.failure {
            FailureKind::MaxOutputTokens => decide_max_output_tokens(input, settings),
            FailureKind::ContextOverflow if input.state.reactive_compactions() == 0 => decide(
                input.failure,
                RecoveryReason::ContextOverflowCompact,
                RecoveryAction::ReactiveCompact,
            ),
            FailureKind::Overloaded => decide_overloaded(input, settings),
            FailureKind::StreamAborted => decide_stream_retry(input, settings),
            FailureKind::EmptyResponse if input.state.empty_retries() == 0 => decide(
                input.failure,
                RecoveryReason::EmptyResponseRetry,
                RecoveryAction::ContinueOutput {
                    attempt: 1,
                    prompt: EMPTY_RESPONSE_PROMPT,
                },
            ),
            FailureKind::Cancelled => decide(
                input.failure,
                RecoveryReason::Cancelled,
                RecoveryAction::Cancel,
            ),
            _ => fail(input.failure),
        }
    }
}

fn decide_max_output_tokens(
    input: RecoveryInput<'_>,
    settings: &RecoverySettings,
) -> RecoveryDecision {
    if !input.state.output_escalated() {
        return decide(
            input.failure,
            RecoveryReason::MaxOutputTokensEscalate,
            RecoveryAction::EscalateMaxOutputTokens {
                max_output_tokens: settings.escalated_max_output_tokens,
            },
        );
    }
    if input.state.continuations() < settings.max_output_continuations {
        return decide(
            input.failure,
            RecoveryReason::MaxOutputTokensContinue,
            RecoveryAction::ContinueOutput {
                attempt: input.state.continuations().saturating_add(1),
                prompt: CONTINUATION_PROMPT,
            },
        );
    }
    fail(input.failure)
}

fn decide_overloaded(input: RecoveryInput<'_>, settings: &RecoverySettings) -> RecoveryDecision {
    if !input.allow_model_fallback {
        return fail(input.failure);
    }
    let attempts = input.provider_attempts.max(1);
    if attempts < settings.overload_fallback_threshold {
        return fail(input.failure);
    }
    let fallback = settings
        .fallback_models
        .iter()
        .find(|model| model.as_str() != input.state.model() && !input.state.has_tried(model));
    if let Some(model) = fallback {
        return decide(
            input.failure,
            RecoveryReason::OverloadFallback,
            RecoveryAction::SwitchModel {
                model: model.clone(),
            },
        );
    }
    fail(input.failure)
}

fn decide_stream_retry(input: RecoveryInput<'_>, settings: &RecoverySettings) -> RecoveryDecision {
    if input.state.stream_retries() < settings.max_stream_retries {
        let attempt = input.state.stream_retries().saturating_add(1);
        return decide(
            input.failure,
            RecoveryReason::StreamRetry,
            RecoveryAction::RetryStream {
                attempt,
                delay_ms: retry_delay_ms(settings, attempt),
            },
        );
    }
    fail(input.failure)
}

fn decide(
    failure: FailureKind,
    reason: RecoveryReason,
    action: RecoveryAction,
) -> RecoveryDecision {
    RecoveryDecision {
        failure,
        reason,
        action,
    }
}

fn fail(failure: FailureKind) -> RecoveryDecision {
    decide(
        failure,
        RecoveryReason::NotRecoverable,
        RecoveryAction::Fail,
    )
}

/// 计算恢复重试延迟：指数退避 + 确定性抖动，供无时钟策略与测试复用。
pub fn retry_delay_ms(settings: &RecoverySettings, attempt: u32) -> u64 {
    let shift = attempt.saturating_sub(1).min(MAX_BACKOFF_SHIFT);
    let ceiling = settings
        .retry_base_delay_ms
        .saturating_mul(1_u64 << shift)
        .min(settings.retry_max_delay_ms);
    let jitter_ceiling = ceiling / JITTER_DIVISOR;
    let jitter = jitter_ceiling.saturating_mul(u64::from(attempt) % JITTER_DIVISOR) / 3;
    ceiling
        .saturating_add(jitter)
        .min(settings.retry_max_delay_ms)
}
