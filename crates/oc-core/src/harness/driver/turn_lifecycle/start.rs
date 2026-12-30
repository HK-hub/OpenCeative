//! Turn 启动阶段：SessionStart/UserPromptSubmit Hook、用户消息与 TurnStarted 持久化。

use std::path::Path;

use oc_agent::AgentRun;
use oc_protocol::{EventKind, MessageAttachment, MessageRole};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::{MessageDraft, RunSnapshot};
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookDecision, HookEvent, HookScope};

use super::super::state_machine::StateMachineAgentLoop;
use super::super::support::phase_name;
use super::super::types::TurnMeta;

const TURN_STARTED_METRIC: &str = "turn.started";

impl StateMachineAgentLoop {
    pub(super) async fn start_turn(
        &self,
        meta: TurnMeta<'_>,
        prompt: Option<String>,
        attachments: Vec<MessageAttachment>,
        cwd: &Path,
        run: &AgentRun,
    ) -> Result<Vec<String>, HarnessError> {
        let mut hook_context = Vec::new();
        let scope = HookScope::with_cwd(meta.session_id, meta.run_id, meta.turn_id, cwd);
        if self
            .messages
            .list_messages(meta.session_id)
            .await?
            .is_empty()
        {
            match self
                .hooks
                .evaluate_async(&HookContext::session_start(scope.clone(), "start"))
                .await
            {
                HookDecision::Block { reason } => {
                    return Err(HarnessError::HookBlocked {
                        event: HookEvent::SessionStart.as_str(),
                        reason,
                    });
                }
                HookDecision::Inject { context } => hook_context.push(context),
                HookDecision::Continue => {}
            }
        }
        let user_message = match prompt {
            Some(prompt) => {
                self.submit_user_prompt(meta, prompt, attachments, cwd, &mut hook_context)
                    .await?
            }
            None => None,
        };
        let payload = json!({
            event_payload::RUN_ID: meta.run_id,
            event_payload::TURN_ID: meta.turn_id,
        });
        let snapshot = RunSnapshot::new(
            meta.run_id,
            meta.session_id,
            meta.turn_id,
            phase_name(run.phase()),
            self.clock.now_ms(),
        )
        .with_model_calls(run.model_calls(), Vec::new());
        self.persist_turn_start(meta.session_id, user_message, payload, snapshot)
            .await?;
        self.telemetry.counter(TURN_STARTED_METRIC, 1, &[]);
        Ok(hook_context)
    }

    async fn submit_user_prompt(
        &self,
        meta: TurnMeta<'_>,
        prompt: String,
        attachments: Vec<MessageAttachment>,
        cwd: &Path,
        hook_context: &mut Vec<String>,
    ) -> Result<Option<MessageDraft>, HarnessError> {
        let scope = HookScope::with_cwd(meta.session_id, meta.run_id, meta.turn_id, cwd);
        let context = HookContext::user_prompt(scope, prompt.clone());
        match self.hooks.evaluate_async(&context).await {
            HookDecision::Block { reason } => Err(HarnessError::HookBlocked {
                event: HookEvent::UserPromptSubmit.as_str(),
                reason,
            }),
            HookDecision::Inject { context } => {
                hook_context.push(context);
                Ok(Some(user_draft(meta, prompt, attachments)))
            }
            HookDecision::Continue => Ok(Some(user_draft(meta, prompt, attachments))),
        }
    }

    async fn persist_turn_start(
        &self,
        session_id: &str,
        user_message: Option<MessageDraft>,
        payload: serde_json::Value,
        snapshot: RunSnapshot,
    ) -> Result<(), HarnessError> {
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                if let Some(draft) = user_message {
                    repos.messages.append_message(draft).await?;
                }
                repos
                    .events
                    .append_event(session_id, EventKind::TurnStarted, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await
    }
}

fn user_draft(
    meta: TurnMeta<'_>,
    prompt: String,
    attachments: Vec<MessageAttachment>,
) -> MessageDraft {
    MessageDraft::text(meta.session_id, MessageRole::User, prompt).with_attachments(attachments)
}
