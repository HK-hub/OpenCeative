//! Stop Hook：turn 结束前的反馈续跑、上限控制与取消/失败观察。

use std::path::Path;

use oc_protocol::MessageRole;

use crate::domain::models::MessageDraft;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookScope, StopOutcome};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

const STOP_HOOK_CONTINUE_METRIC: &str = "hook.stop.continue";
const STOP_HOOK_CAP_METRIC: &str = "hook.stop.block_cap_exceeded";
const FEEDBACK_PREFIX: &str = "[harness] Stop Hook 要求继续完善当前 turn。以下是 Hook 注入的反馈，不是用户输入；请按反馈调整后再结束本轮：\n";
const FEEDBACK_OPEN: &str = "<stop-hook-feedback attempt=\"";
const FEEDBACK_BODY_OPEN: &str = "\">\n";
const FEEDBACK_CLOSE: &str = "\n</stop-hook-feedback>";
const TRUNCATED_SUFFIX: &str = "\n...[Stop Hook 反馈已截断]";

impl StateMachineAgentLoop {
    /// 评估 Stop Hook；返回需要续跑的反馈文本，返回 `None` 表示正常结束。
    pub(super) async fn stop_hook_feedback(
        &self,
        state: &LoopState<'_>,
        final_response: &str,
        stop_hook_active: bool,
        continuations: u32,
    ) -> Option<String> {
        let scope = HookScope::with_cwd(
            &state.session.id,
            state.meta.run_id,
            state.meta.turn_id,
            &state.cwd,
        );
        let context = HookContext::stop(
            scope,
            StopOutcome::Completed,
            Some(final_response.to_owned()),
            stop_hook_active,
        );
        let outcome = self.hooks.evaluate_async(&context).await;
        let reason = match outcome.block_reason() {
            Some(reason) => reason.to_owned(),
            None => match outcome.context_text() {
                Some(context) => context,
                None => return None,
            },
        };
        let trimmed = reason.trim();
        if trimmed.is_empty() {
            tracing::warn!(
                session_id = %state.session.id,
                "Stop Hook 要求续跑但未提供反馈，忽略"
            );
            return None;
        }
        let cap = state.settings.stop_hook_block_cap;
        if usize::try_from(continuations).unwrap_or(usize::MAX) >= cap {
            self.telemetry.counter(STOP_HOOK_CAP_METRIC, 1, &[]);
            tracing::warn!(
                session_id = %state.session.id,
                cap,
                "Stop Hook 连续阻断达到上限，按当前答复结束 turn"
            );
            return None;
        }
        self.telemetry.counter(STOP_HOOK_CONTINUE_METRIC, 1, &[]);
        Some(trimmed.to_owned())
    }

    /// 将 Stop Hook 反馈写入会话消息流，作为下一模型步反馈。
    pub(super) async fn deliver_stop_feedback(
        &self,
        state: &LoopState<'_>,
        attempt: u32,
        feedback: &str,
    ) -> Result<(), HarnessError> {
        let message = self.format_stop_feedback(
            attempt,
            feedback,
            state.settings.hooks.stop_feedback_max_chars,
        );
        self.messages
            .append_message(MessageDraft::text(
                state.session.id.clone(),
                MessageRole::User,
                message,
            ))
            .await?;
        Ok(())
    }

    /// 观察用户/调度器取消（不续跑）。
    pub(super) async fn observe_interrupt(&self, meta: TurnMeta<'_>, cwd: &Path) {
        let scope = HookScope::with_cwd(meta.session_id, meta.run_id, meta.turn_id, cwd);
        let context = HookContext::interrupt(scope);
        let _ = self.hooks.evaluate_async(&context).await;
    }

    /// 观察 turn 失败终止（不续跑）。
    pub(super) async fn observe_stop_failure(
        &self,
        meta: TurnMeta<'_>,
        cwd: &Path,
        error_code: &str,
    ) {
        let scope = HookScope::with_cwd(meta.session_id, meta.run_id, meta.turn_id, cwd);
        let context = HookContext::stop_failure(scope, error_code);
        let _ = self.hooks.evaluate_async(&context).await;
    }

    fn format_stop_feedback(&self, attempt: u32, feedback: &str, max_chars: usize) -> String {
        let body = truncate_chars(feedback, max_chars);
        format!(
            "{FEEDBACK_PREFIX}{FEEDBACK_OPEN}{attempt}{FEEDBACK_BODY_OPEN}{body}{FEEDBACK_CLOSE}"
        )
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 || text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut truncated: String = text.chars().take(max_chars).collect();
    truncated.push_str(TRUNCATED_SUFFIX);
    truncated
}
