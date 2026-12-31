//! Turn 启动阶段 Hook：SessionStart/SessionReady/TurnStart 与 UserPromptSubmit 编排。

use oc_protocol::{MessageAttachment, MessageRole};

use crate::domain::models::MessageDraft;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{
    HookContext, HookEvent, HookPayload, HookScope, SessionPayload, TurnPayload,
};
use crate::harness::prompts::PromptVariables;
use crate::harness::settings::HarnessSettings;

use super::super::hook_events::hook_blocked;
use super::super::state_machine::StateMachineAgentLoop;
use super::super::types::TurnMeta;

const SESSION_START_TRIGGER: &str = "start";

pub(super) struct TurnHookSummary<'a> {
    pub(super) session_was_empty: bool,
    pub(super) from_inbox: bool,
    pub(super) top_level: bool,
    pub(super) settings: &'a HarnessSettings,
}

impl StateMachineAgentLoop {
    pub(super) async fn run_session_start_hook(
        &self,
        scope: &HookScope,
        session_was_empty: bool,
        settings: &HarnessSettings,
        hook_context: &mut Vec<String>,
    ) -> Result<(), HarnessError> {
        if !session_was_empty {
            return Ok(());
        }
        let payload = SessionPayload {
            source: Some(SESSION_START_TRIGGER.to_owned()),
            model: Some(settings.default_model.clone()),
            template: Some(settings.prompt_template.clone()),
            platform: Some(PromptVariables::detect_platform().to_owned()),
            shell: Some(settings.command_shell.as_str().to_owned()),
            ..SessionPayload::default()
        };
        let outcome = self
            .hooks
            .evaluate_async(&HookContext::new(
                HookEvent::SessionStart,
                scope.clone(),
                HookPayload::Session(payload),
            ))
            .await;
        if let Some(error) = hook_blocked(HookEvent::SessionStart, &outcome) {
            return Err(error);
        }
        push_strings(hook_context, outcome.additional_context());
        Ok(())
    }

    pub(super) async fn emit_turn_start_hooks(
        &self,
        scope: &HookScope,
        summary: TurnHookSummary<'_>,
        hook_context: &mut Vec<String>,
    ) -> Result<(), HarnessError> {
        if summary.session_was_empty {
            let payload = SessionPayload::ready(
                summary.settings.default_model.clone(),
                summary.settings.prompt_template.clone(),
                self.tools.names().len(),
            );
            let outcome = self
                .hooks
                .evaluate_async(&HookContext::session_ready(scope.clone(), payload))
                .await;
            if let Some(error) = hook_blocked(HookEvent::SessionReady, &outcome) {
                return Err(error);
            }
            push_strings(hook_context, outcome.additional_context());
        }
        let payload = TurnPayload {
            model: Some(summary.settings.default_model.clone()),
            from_inbox: summary.from_inbox,
            top_level: summary.top_level,
        };
        let outcome = self
            .hooks
            .evaluate_async(&HookContext::turn_start(scope.clone(), payload))
            .await;
        if let Some(error) = hook_blocked(HookEvent::TurnStart, &outcome) {
            return Err(error);
        }
        push_strings(hook_context, outcome.additional_context());
        Ok(())
    }

    pub(super) async fn submit_user_prompt(
        &self,
        meta: TurnMeta<'_>,
        scope: &HookScope,
        prompt: String,
        attachments: Vec<MessageAttachment>,
        hook_context: &mut Vec<String>,
    ) -> Result<Option<MessageDraft>, HarnessError> {
        let context = HookContext::user_prompt_with_attachments(
            scope.clone(),
            prompt.clone(),
            attachments.len(),
        );
        let outcome = self.hooks.evaluate_async(&context).await;
        if let Some(error) = hook_blocked(HookEvent::UserPromptSubmit, &outcome) {
            return Err(error);
        }
        push_strings(hook_context, outcome.additional_context());
        Ok(Some(user_draft(meta, prompt, attachments)))
    }
}

fn push_strings(target: &mut Vec<String>, contexts: &[String]) {
    for context in contexts {
        let trimmed = context.trim();
        if !trimmed.is_empty() && !target.iter().any(|existing| existing == trimmed) {
            target.push(trimmed.to_owned());
        }
    }
}

fn user_draft(
    meta: TurnMeta<'_>,
    prompt: String,
    attachments: Vec<MessageAttachment>,
) -> MessageDraft {
    MessageDraft::text(meta.session_id, MessageRole::User, prompt).with_attachments(attachments)
}
