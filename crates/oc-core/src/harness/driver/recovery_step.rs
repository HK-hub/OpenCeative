//! 模型步错误恢复：分类、决策、动作执行与事件/指标。

use std::time::Duration;

use oc_protocol::EventKind;
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, ModelSwitchPayload};
use crate::harness::provider::{ChatResponse, ProviderError};
use crate::harness::recovery::{FailureKind, RecoveryAction, RecoveryDecision, RecoveryInput};

use super::loop_runner::LoopState;
use super::model_step::to_message_reasoning;
use super::state_machine::StateMachineAgentLoop;

const RECOVERY_ATTEMPTED_METRIC: &str = "recovery.attempted";
const RECOVERY_EXHAUSTED_METRIC: &str = "recovery.exhausted";
const RECOVERY_REASON_ATTR: &str = "reason";
const RECOVERY_ACTION_ATTR: &str = "action";

/// 恢复动作执行结果。
pub(super) enum RecoveryOutcome {
    /// 已执行恢复，调用方应重试同一模型步。
    Retried {
        /// 重试前是否需要重建上下文（压缩、模型切换、追加续写消息）。
        rebuild_context: bool,
    },
    /// 输出截断恢复已耗尽，按截断内容正常收尾。
    FinishTruncated,
    /// 未能恢复，调用方应保留原始错误。
    NotRecoverable,
}

impl StateMachineAgentLoop {
    /// 计算恢复决策。
    pub(super) fn decide_recovery(
        &self,
        state: &LoopState<'_>,
        failure: FailureKind,
        provider_attempts: u32,
        finish_reason: Option<&str>,
    ) -> RecoveryDecision {
        self.recovery_policy.decide(RecoveryInput {
            failure,
            state: &state.recovery,
            settings: &state.settings.recovery,
            provider_attempts,
            finish_reason,
            allow_model_fallback: state.allow_model_fallback(),
        })
    }

    /// 执行恢复动作；事件写入失败不阻断恢复，仅记录告警。
    pub(super) async fn apply_model_recovery(
        &self,
        state: &mut LoopState<'_>,
        decision: &RecoveryDecision,
        response: Option<&ChatResponse>,
        cancel: &watch::Receiver<bool>,
    ) -> Result<RecoveryOutcome, HarnessError> {
        if let Some(outcome) = self
            .apply_recovery_action(state, decision, response, cancel)
            .await?
        {
            return Ok(outcome);
        }
        self.emit_recovery(state, decision).await;
        Ok(RecoveryOutcome::Retried {
            rebuild_context: retry_rebuilds_context(&decision.action),
        })
    }

    async fn apply_recovery_action(
        &self,
        state: &mut LoopState<'_>,
        decision: &RecoveryDecision,
        response: Option<&ChatResponse>,
        cancel: &watch::Receiver<bool>,
    ) -> Result<Option<RecoveryOutcome>, HarnessError> {
        match &decision.action {
            RecoveryAction::EscalateMaxOutputTokens { max_output_tokens } => {
                state.recovery.record_escalation(*max_output_tokens);
            }
            RecoveryAction::ContinueOutput { prompt, .. } => {
                self.apply_continuation(state, decision.failure, response, prompt)
                    .await?;
            }
            RecoveryAction::ReactiveCompact => {
                if self
                    .recover_context_overflow(state, cancel.clone())
                    .await?
                    .is_none()
                {
                    return Ok(Some(RecoveryOutcome::NotRecoverable));
                }
                state.recovery.record_reactive_compaction();
            }
            RecoveryAction::SwitchModel { model } => {
                if !state.allow_model_fallback() {
                    return Ok(Some(RecoveryOutcome::NotRecoverable));
                }
                let payload = ModelSwitchPayload {
                    from_model: state.effective_model().to_owned(),
                    to_model: model.clone(),
                    reason: decision.reason.as_str().to_owned(),
                    source: "auto".to_owned(),
                };
                let pre = self
                    .hooks
                    .evaluate_async(&HookContext::pre_model_switch(
                        self.hook_scope(state),
                        payload.clone(),
                    ))
                    .await;
                if let Some(reason) = pre.block_reason() {
                    tracing::warn!(model = %model, %reason, "PreModelSwitch Hook 阻断模型切换");
                    return Ok(Some(RecoveryOutcome::NotRecoverable));
                }
                super::hook_events::push_hook_context(state, pre.additional_context());
                state.recovery.switch_model(model.clone());
                let post = self
                    .hooks
                    .evaluate_async(&HookContext::post_model_switch(
                        self.hook_scope(state),
                        payload,
                    ))
                    .await;
                super::hook_events::push_hook_context(state, post.additional_context());
            }
            RecoveryAction::RetryStream { delay_ms, .. } => {
                wait_with_cancel(*delay_ms, cancel).await?;
                state.recovery.record_stream_retry();
            }
            RecoveryAction::Fail => {
                let outcome =
                    if decision.failure == FailureKind::MaxOutputTokens && response.is_some() {
                        RecoveryOutcome::FinishTruncated
                    } else {
                        RecoveryOutcome::NotRecoverable
                    };
                return Ok(Some(outcome));
            }
            RecoveryAction::Cancel => return Err(HarnessError::Cancelled),
        }
        Ok(None)
    }

    async fn apply_continuation(
        &self,
        state: &mut LoopState<'_>,
        failure: FailureKind,
        response: Option<&ChatResponse>,
        prompt: &str,
    ) -> Result<(), HarnessError> {
        if let Some(response) = response {
            self.persist_partial_response(state, response).await?;
        }
        self.messages
            .append_message(MessageDraft::text(
                state.session.id.clone(),
                oc_protocol::MessageRole::User,
                prompt.to_owned(),
            ))
            .await?;
        if failure == FailureKind::EmptyResponse {
            state.recovery.record_empty_retry();
        } else {
            state.recovery.record_continuation();
        }
        Ok(())
    }

    async fn persist_partial_response(
        &self,
        state: &LoopState<'_>,
        response: &ChatResponse,
    ) -> Result<(), HarnessError> {
        let content = response.content.clone().unwrap_or_default();
        if content.trim().is_empty() && response.reasoning.is_empty() {
            return Ok(());
        }
        let draft = MessageDraft::assistant(
            state.session.id.clone(),
            content.clone(),
            to_message_reasoning(&response.reasoning),
            Vec::new(),
        );
        let payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::CONTENT: content,
        });
        let session_id = state.session.id.as_str();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos.messages.append_message(draft).await?;
                repos
                    .events
                    .append_event(session_id, EventKind::AssistantMessage, payload)
                    .await?;
                Ok(())
            },
        )
        .await
    }

    pub(super) async fn emit_recovery(&self, state: &LoopState<'_>, decision: &RecoveryDecision) {
        self.telemetry.counter(
            RECOVERY_ATTEMPTED_METRIC,
            1,
            &[
                (RECOVERY_REASON_ATTR, decision.reason.as_str()),
                (RECOVERY_ACTION_ATTR, decision.action.as_str()),
            ],
        );
        let mut payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::REASON: decision.reason.as_str(),
            event_payload::RECOVERY_ACTION: decision.action.as_str(),
            event_payload::RECOVERY_MODEL: state.recovery.model(),
        });
        if let Some(attempt) = decision.action.attempt() {
            payload[event_payload::RECOVERY_ATTEMPT] = json!(attempt);
        }
        if let Err(error) = self
            .append_event(&state.session.id, EventKind::RecoveryAttempted, payload)
            .await
        {
            tracing::warn!(error = %error, "恢复事件写入失败");
        }
    }

    /// 记录恢复耗尽指标（不影响 turn 的最终结果）。
    pub(super) fn record_recovery_exhausted(&self, failure: FailureKind) {
        self.telemetry.counter(
            RECOVERY_EXHAUSTED_METRIC,
            1,
            &[(RECOVERY_REASON_ATTR, failure.as_str())],
        );
    }
}

fn retry_rebuilds_context(action: &RecoveryAction) -> bool {
    matches!(
        action,
        RecoveryAction::ContinueOutput { .. }
            | RecoveryAction::ReactiveCompact
            | RecoveryAction::SwitchModel { .. }
    )
}

pub(super) fn provider_attempts(error: &HarnessError) -> u32 {
    match error {
        HarnessError::Provider(ProviderError::Overloaded { attempts, .. }) => (*attempts).max(1),
        _ => 1,
    }
}

async fn wait_with_cancel(
    delay_ms: u64,
    cancel: &watch::Receiver<bool>,
) -> Result<(), HarnessError> {
    let mut cancel = cancel.clone();
    if *cancel.borrow() {
        return Err(HarnessError::Cancelled);
    }
    if delay_ms == 0 {
        return Ok(());
    }
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => Ok(()),
        _ = cancel.changed() => Err(HarnessError::Cancelled),
    }
}
