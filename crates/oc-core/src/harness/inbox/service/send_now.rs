//! Inbox 立即发送命令：新消息入队置顶或提升既有 pending 项，取消活动 turn 并唤醒调度器。

use oc_protocol::{InboxSendNowParams, InboxSendNowResult};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::repositories::{
    InboxDelivery, InboxEnqueue, InboxItem, InboxPriority, InboxStatus, WakeSource,
    with_unit_of_work,
};

use super::super::error::InboxError;
use super::DefaultInboxService;
use super::support::{
    ACTION_SEND_NOW, append_enqueued_event, append_resumed_event, item_dto, map_enqueue_store_error,
};

impl DefaultInboxService {
    pub(super) async fn send_now_command(
        &self,
        params: InboxSendNowParams,
    ) -> Result<InboxSendNowResult, InboxError> {
        self.authorize(&params.session_id, &params.client_id, params.lease_epoch)
            .await?;
        if params.item_id.is_some() == params.content.is_some() {
            return Err(InboxError::InvalidArguments(
                "send_now 必须且只能提供 item_id 或 content 之一".to_owned(),
            ));
        }
        let session_id = params.session_id.clone();
        let now = self.clock.now_ms();
        let (item, should_signal) = if let Some(item_id) = params.item_id {
            self.send_now_existing(&session_id, &item_id, now).await?
        } else {
            let content = params.content.unwrap_or_default();
            let (_session, settings) = self.session_and_settings(&session_id).await?;
            self.validate_content(&settings, &content, &params.attachments)?;
            self.send_now_content(SendNowContent {
                session_id: session_id.clone(),
                content,
                attachments: params.attachments,
                client_request_id: params.client_request_id,
                now,
                max_pending: settings.inbox.max_pending_items,
                max_terminal: settings.inbox.max_terminal_items,
            })
            .await?
        };
        let cancel_requested = if should_signal {
            self.turns.cancel(&session_id)
        } else {
            false
        };
        if item.status == InboxStatus::Pending {
            self.session_runner
                .request_wake(&session_id, WakeSource::Inbox);
        }
        Ok(InboxSendNowResult {
            item: item_dto(&item),
            cancel_requested,
        })
    }

    async fn send_now_existing(
        &self,
        session_id: &str,
        item_id: &str,
        now: u64,
    ) -> Result<(InboxItem, bool), InboxError> {
        let current = self
            .repositories
            .inbox
            .get(session_id, item_id)
            .await?
            .ok_or_else(|| InboxError::NotFound(item_id.to_owned()))?;
        if current.status != InboxStatus::Pending {
            return Err(InboxError::Conflict("仅 pending 消息可立即发送".to_owned()));
        }
        let (_session, settings) = self.session_and_settings(session_id).await?;
        let item = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<InboxItem, InboxError> {
                let pending = repos.inbox.list_pending(session_id).await?;
                let already = pending.first().is_some_and(|first| {
                    first.id == item_id && first.priority == InboxPriority::Immediate
                });
                let updated = repos
                    .inbox
                    .send_now_existing(session_id, item_id, now)
                    .await?
                    .ok_or_else(|| InboxError::Conflict("消息已不在 pending".to_owned()))?;
                let was_paused = repos.inbox.inbox_state(session_id).await?;
                repos.inbox.clear_paused(session_id, now).await?;
                if !already {
                    repos
                        .events
                        .append_event(
                            session_id,
                            oc_protocol::EventKind::InboxUpdated,
                            json!({
                                event_payload::ITEM_ID: updated.id,
                                event_payload::ACTION: ACTION_SEND_NOW,
                            }),
                        )
                        .await?;
                }
                if was_paused.is_some() {
                    append_resumed_event(repos, session_id, pending.len() as u64).await?;
                }
                repos
                    .inbox
                    .prune_terminal(session_id, settings.inbox.max_terminal_items)
                    .await?;
                repos
                    .session_runner
                    .mark_wake(session_id, WakeSource::Inbox, now)
                    .await?;
                Ok(updated)
            },
        )
        .await?;
        Ok((item, true))
    }

    async fn send_now_content(
        &self,
        request: SendNowContent,
    ) -> Result<(InboxItem, bool), InboxError> {
        let SendNowContent {
            session_id,
            content,
            attachments,
            client_request_id,
            now,
            max_pending,
            max_terminal,
        } = request;
        let (item, pending) = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<(InboxItem, bool), InboxError> {
                let outcome = repos
                    .inbox
                    .enqueue(InboxEnqueue {
                        session_id: session_id.clone(),
                        content,
                        attachments,
                        delivery: InboxDelivery::Queue,
                        priority: InboxPriority::Immediate,
                        client_request_id,
                        place_front: true,
                        max_pending: Some(max_pending),
                        now_ms: now,
                    })
                    .await
                    .map_err(map_enqueue_store_error)?;
                if outcome.created {
                    append_enqueued_event(repos, &outcome.item).await?;
                }
                let was_paused = repos.inbox.inbox_state(&session_id).await?;
                repos.inbox.clear_paused(&session_id, now).await?;
                let count = repos.inbox.count_pending(&session_id).await?;
                if was_paused.is_some() {
                    append_resumed_event(repos, &session_id, count).await?;
                }
                repos
                    .inbox
                    .prune_terminal(&session_id, max_terminal)
                    .await?;
                let should_signal = outcome.item.status == InboxStatus::Pending;
                if should_signal {
                    repos
                        .session_runner
                        .mark_wake(&session_id, WakeSource::Inbox, now)
                        .await?;
                }
                Ok((outcome.item, should_signal))
            },
        )
        .await?;
        Ok((item, pending))
    }
}

struct SendNowContent {
    session_id: String,
    content: String,
    attachments: Vec<oc_protocol::MessageAttachment>,
    client_request_id: Option<String>,
    now: u64,
    max_pending: usize,
    max_terminal: usize,
}
