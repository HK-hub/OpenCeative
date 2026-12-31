//! Turn 启动持久化：Inbox 投递、自动检查点、`TurnStarted` 与初始快照同事务写入。

use oc_protocol::EventKind;
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::{MessageDraft, RunSnapshot};
use crate::domain::repositories::{
    CheckpointDraft, InboxDelivery, InboxPriority, Repositories, with_unit_of_work,
};
use crate::harness::error::HarnessError;

use super::super::super::state_machine::StateMachineAgentLoop;
use super::super::super::types::TurnMeta;

/// Inbox 批次中单条消息的投递信息。
pub(super) struct InboxMeta {
    pub(super) item_id: String,
    pub(super) delivery: InboxDelivery,
    pub(super) priority: InboxPriority,
}

/// 启动阶段待持久化的完整快照。
pub(super) struct PersistTurnStart<'a> {
    pub(super) meta: TurnMeta<'a>,
    pub(super) drafts: Vec<(MessageDraft, Option<InboxMeta>)>,
    pub(super) checkpoint: Option<CheckpointDraft>,
    pub(super) payload: serde_json::Value,
    pub(super) snapshot: RunSnapshot,
}

impl StateMachineAgentLoop {
    pub(super) async fn persist_turn_start(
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
        let now_ms = self.clock.now_ms();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                let delivered_any =
                    persist_deliveries(repos, drafts, session_id, turn_id, now_ms).await?;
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

async fn persist_deliveries(
    repos: &Repositories,
    drafts: Vec<(MessageDraft, Option<InboxMeta>)>,
    session_id: &str,
    turn_id: &str,
    now_ms: u64,
) -> Result<bool, HarnessError> {
    let mut delivered_any = false;
    for (draft, inbox) in drafts {
        let message = repos.messages.append_message(draft).await?;
        if let Some(item) = inbox {
            let record = InboxDeliveryRecord {
                session_id,
                turn_id,
                message_id: &message.id,
                item: &item,
                now_ms,
            };
            append_inbox_delivery(repos, record).await?;
            delivered_any = true;
        }
    }
    Ok(delivered_any)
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
