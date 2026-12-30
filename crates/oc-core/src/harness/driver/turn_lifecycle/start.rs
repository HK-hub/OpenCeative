//! Turn 启动阶段：Hook、Inbox 批次投递、自动检查点与 TurnStarted 原子持久化。

use std::path::Path;

use oc_agent::AgentRun;
use oc_protocol::{EventKind, MessageAttachment, MessageRole};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::{MessageDraft, RunSnapshot};
use crate::domain::repositories::{
    CheckpointDraft, InboxDelivery, InboxPriority, Repositories, with_unit_of_work,
};
use crate::harness::checkpoint::TurnCheckpointContext;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookDecision, HookEvent, HookScope};
use crate::harness::settings::HarnessSettings;

use super::super::state_machine::StateMachineAgentLoop;
use super::super::support::phase_name;
use super::super::types::TurnMeta;

const TURN_STARTED_METRIC: &str = "turn.started";
const SESSION_START_TRIGGER: &str = "start";
const MISSING_USER_DRAFT_ERROR: &str = "用户输入缺少消息草稿";

pub(super) struct StartTurnInput {
    pub(super) prompt: Option<String>,
    pub(super) attachments: Vec<MessageAttachment>,
    pub(super) from_inbox: bool,
    pub(super) top_level: bool,
}

struct UserInput {
    prompt: String,
    attachments: Vec<MessageAttachment>,
    inbox: Option<InboxMeta>,
}

struct InboxMeta {
    item_id: String,
    delivery: InboxDelivery,
    priority: InboxPriority,
}

impl StateMachineAgentLoop {
    pub(super) async fn start_turn(
        &self,
        meta: TurnMeta<'_>,
        input: StartTurnInput,
        cwd: &Path,
        run: &AgentRun,
        settings: &HarnessSettings,
    ) -> Result<Vec<String>, HarnessError> {
        let mut hook_context = Vec::new();
        self.run_session_start_hook(meta, cwd, &mut hook_context)
            .await?;
        let top_level = input.top_level;
        let inputs = self.collect_user_inputs(meta, input).await?;
        let drafts = self
            .submit_user_prompts(meta, inputs, cwd, &mut hook_context)
            .await?;
        let checkpoint = self
            .capture_turn_checkpoint(meta, cwd, settings, top_level)
            .await;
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
        let start = PersistTurnStart {
            meta,
            drafts,
            checkpoint,
            payload,
            snapshot,
        };
        self.persist_turn_start(start, settings.inbox.max_terminal_items)
            .await?;
        self.telemetry.counter(TURN_STARTED_METRIC, 1, &[]);
        Ok(hook_context)
    }

    async fn run_session_start_hook(
        &self,
        meta: TurnMeta<'_>,
        cwd: &Path,
        hook_context: &mut Vec<String>,
    ) -> Result<(), HarnessError> {
        if !self
            .messages
            .list_messages(meta.session_id)
            .await?
            .is_empty()
        {
            return Ok(());
        }
        let scope = HookScope::with_cwd(meta.session_id, meta.run_id, meta.turn_id, cwd);
        match self
            .hooks
            .evaluate_async(&HookContext::session_start(scope, SESSION_START_TRIGGER))
            .await
        {
            HookDecision::Block { reason } => Err(HarnessError::HookBlocked {
                event: HookEvent::SessionStart.as_str(),
                reason,
            }),
            HookDecision::Inject { context } => {
                hook_context.push(context);
                Ok(())
            }
            HookDecision::Continue => Ok(()),
        }
    }

    async fn submit_user_prompts(
        &self,
        meta: TurnMeta<'_>,
        inputs: Vec<UserInput>,
        cwd: &Path,
        hook_context: &mut Vec<String>,
    ) -> Result<Vec<(MessageDraft, Option<InboxMeta>)>, HarnessError> {
        let mut drafts = Vec::with_capacity(inputs.len());
        for input in inputs {
            for attachment in &input.attachments {
                attachment
                    .validate()
                    .map_err(HarnessError::InvalidAttachment)?;
            }
            let draft = self
                .submit_user_prompt(meta, input.prompt, input.attachments, cwd, hook_context)
                .await?
                .ok_or_else(|| HarnessError::Internal(MISSING_USER_DRAFT_ERROR.to_owned()))?;
            drafts.push((draft, input.inbox));
        }
        Ok(drafts)
    }

    async fn collect_user_inputs(
        &self,
        meta: TurnMeta<'_>,
        input: StartTurnInput,
    ) -> Result<Vec<UserInput>, HarnessError> {
        if input.from_inbox {
            let batch = self.inbox.select_idle_batch(meta.session_id).await?;
            if batch.is_empty() {
                return Err(HarnessError::Internal(
                    "Inbox 调度选择的批次为空".to_owned(),
                ));
            }
            return Ok(batch
                .into_iter()
                .map(|item| UserInput {
                    prompt: item.content,
                    attachments: item.attachments,
                    inbox: Some(InboxMeta {
                        item_id: item.id,
                        delivery: item.delivery,
                        priority: item.priority,
                    }),
                })
                .collect());
        }
        Ok(input
            .prompt
            .map(|prompt| UserInput {
                prompt,
                attachments: input.attachments,
                inbox: None,
            })
            .into_iter()
            .collect())
    }

    async fn capture_turn_checkpoint(
        &self,
        meta: TurnMeta<'_>,
        cwd: &Path,
        settings: &HarnessSettings,
        top_level: bool,
    ) -> Option<CheckpointDraft> {
        if !top_level {
            return None;
        }
        let head_message_id = match self.messages.active_head_message_id(meta.session_id).await {
            Ok(head) => head,
            Err(error) => {
                tracing::warn!(error = %error, "读取活动头失败，跳过自动检查点");
                return None;
            }
        };
        let todos = match self.todos.list(meta.session_id).await {
            Ok(todos) => todos,
            Err(error) => {
                tracing::warn!(error = %error, "读取待办失败，跳过自动检查点");
                return None;
            }
        };
        let context = TurnCheckpointContext {
            session_id: meta.session_id.to_owned(),
            run_id: meta.run_id.to_owned(),
            turn_id: meta.turn_id.to_owned(),
            cwd: cwd.to_path_buf(),
            head_message_id,
            todos,
            settings: settings.checkpoint.clone(),
        };
        match self.checkpoints.capture_turn_checkpoint(context).await {
            Ok(draft) => draft,
            Err(error) => {
                tracing::warn!(code = error.failure_code(), "自动检查点捕获失败，turn 继续");
                None
            }
        }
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
        start: PersistTurnStart<'_>,
        max_terminal_items: usize,
    ) -> Result<(), HarnessError> {
        let PersistTurnStart {
            meta,
            drafts,
            checkpoint,
            payload,
            snapshot,
        } = start;
        let session_id = meta.session_id;
        let turn_id = meta.turn_id;
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                let mut delivered_any = false;
                for (draft, inbox) in drafts {
                    let message = repos.messages.append_message(draft).await?;
                    if let Some(item) = inbox {
                        let record = InboxDeliveryRecord {
                            session_id,
                            turn_id,
                            message_id: &message.id,
                            item: &item,
                            now_ms: self.clock.now_ms(),
                        };
                        append_inbox_delivery(repos, record).await?;
                        delivered_any = true;
                    }
                }
                if delivered_any {
                    repos
                        .inbox
                        .prune_terminal(session_id, max_terminal_items)
                        .await?;
                }
                if let Some(draft) = checkpoint {
                    persist_created_checkpoint(repos, session_id, draft).await?;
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

struct PersistTurnStart<'a> {
    meta: TurnMeta<'a>,
    drafts: Vec<(MessageDraft, Option<InboxMeta>)>,
    checkpoint: Option<CheckpointDraft>,
    payload: serde_json::Value,
    snapshot: RunSnapshot,
}

struct InboxDeliveryRecord<'a> {
    session_id: &'a str,
    turn_id: &'a str,
    message_id: &'a str,
    item: &'a InboxMeta,
    now_ms: u64,
}

async fn append_inbox_delivery(
    repos: &Repositories,
    record: InboxDeliveryRecord<'_>,
) -> Result<(), HarnessError> {
    if !repos
        .inbox
        .mark_delivered(
            record.session_id,
            &record.item.item_id,
            record.message_id,
            record.turn_id,
            record.now_ms,
        )
        .await?
    {
        return Err(HarnessError::Internal(
            "inbox 消息在投递前已取消或已投递".to_owned(),
        ));
    }
    repos
        .events
        .append_event(
            record.session_id,
            EventKind::InboxDelivered,
            json!({
                event_payload::ITEM_ID: record.item.item_id,
                event_payload::MESSAGE_ID: record.message_id,
                event_payload::TURN_ID: record.turn_id,
                event_payload::DELIVERY: record.item.delivery.as_str(),
                event_payload::PRIORITY: record.item.priority.as_str(),
            }),
        )
        .await?;
    Ok(())
}

async fn persist_created_checkpoint(
    repos: &Repositories,
    session_id: &str,
    draft: CheckpointDraft,
) -> Result<(), HarnessError> {
    let saved = repos.checkpoints.create(draft).await?;
    repos
        .events
        .append_event(
            session_id,
            EventKind::CheckpointCreated,
            json!({
                event_payload::CHECKPOINT_ID: saved.id,
                event_payload::KIND: saved.kind.as_str(),
                event_payload::ORDINAL: saved.ordinal,
                event_payload::ANCHOR_MESSAGE_ID: saved.anchor_message_id,
                event_payload::WORKSPACE_STATUS: saved.workspace_status.as_str(),
            }),
        )
        .await?;
    Ok(())
}

fn user_draft(
    meta: TurnMeta<'_>,
    prompt: String,
    attachments: Vec<MessageAttachment>,
) -> MessageDraft {
    MessageDraft::text(meta.session_id, MessageRole::User, prompt).with_attachments(attachments)
}
