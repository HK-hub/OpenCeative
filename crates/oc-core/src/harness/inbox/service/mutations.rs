//! Inbox 入队、编辑、取消、Steer 与重排命令。

use oc_protocol::{
    EventKind, InboxCancelParams, InboxCancelResult, InboxEditParams, InboxEditResult,
    InboxEnqueueParams, InboxEnqueueResult, InboxReorderParams, InboxReorderResult,
    InboxSteerParams, InboxSteerResult,
};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::{
    InboxDelivery, InboxEnqueue, InboxItem, InboxPriority, InboxStatus, WakeSource,
    with_unit_of_work,
};

use super::super::error::InboxError;
use super::DefaultInboxService;
use super::support::{
    ACTION_EDITED, ACTION_REORDERED, ACTION_STEERED, append_enqueued_event, item_dto, map_delivery,
    map_enqueue_store_error,
};

impl DefaultInboxService {
    pub(super) async fn enqueue_command(
        &self,
        params: InboxEnqueueParams,
    ) -> Result<InboxEnqueueResult, InboxError> {
        self.authorize(&params.session_id, &params.client_id, params.lease_epoch)
            .await?;
        let (_session, settings) = self.session_and_settings(&params.session_id).await?;
        self.validate_content(&settings, &params.content, &params.attachments)?;
        let now = self.clock.now_ms();
        let delivery = map_delivery(params.delivery);
        let session_id = params.session_id.clone();
        let (item, created) = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<(InboxItem, bool), InboxError> {
                let outcome = repos
                    .inbox
                    .enqueue(InboxEnqueue {
                        session_id: session_id.clone(),
                        content: params.content,
                        attachments: params.attachments,
                        delivery,
                        priority: InboxPriority::Normal,
                        client_request_id: params.client_request_id.clone(),
                        place_front: false,
                        max_pending: Some(settings.inbox.max_pending_items),
                        now_ms: now,
                    })
                    .await
                    .map_err(map_enqueue_store_error)?;
                if outcome.created {
                    append_enqueued_event(repos, &outcome.item).await?;
                    repos
                        .inbox
                        .prune_terminal(&session_id, settings.inbox.max_terminal_items)
                        .await?;
                    repos
                        .session_runner
                        .mark_wake(&session_id, WakeSource::Inbox, now)
                        .await?;
                }
                Ok((outcome.item, outcome.created))
            },
        )
        .await?;
        if created {
            self.session_runner
                .request_wake(&item.session_id, WakeSource::Inbox);
        }
        Ok(InboxEnqueueResult {
            item: item_dto(&item),
        })
    }

    pub(super) async fn edit_command(
        &self,
        params: InboxEditParams,
    ) -> Result<InboxEditResult, InboxError> {
        self.authorize(&params.session_id, &params.client_id, params.lease_epoch)
            .await?;
        let (_session, settings) = self.session_and_settings(&params.session_id).await?;
        let current = self
            .repositories
            .inbox
            .get(&params.session_id, &params.item_id)
            .await?
            .ok_or_else(|| InboxError::NotFound(params.item_id.clone()))?;
        if current.status != InboxStatus::Pending {
            return Err(InboxError::Conflict("仅 pending 消息可编辑".to_owned()));
        }
        let attachments = params.attachments.unwrap_or(current.attachments);
        self.validate_content(&settings, &params.content, &attachments)?;
        let now = self.clock.now_ms();
        let session_id = params.session_id.clone();
        let item = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<InboxItem, InboxError> {
                let updated = repos
                    .inbox
                    .edit(
                        &session_id,
                        &params.item_id,
                        params.content,
                        attachments,
                        now,
                    )
                    .await?
                    .ok_or_else(|| InboxError::Conflict("消息已不在 pending".to_owned()))?;
                repos
                    .events
                    .append_event(
                        &session_id,
                        EventKind::InboxUpdated,
                        json!({
                            event_payload::ITEM_ID: updated.id,
                                event_payload::ACTION: ACTION_EDITED,
                        }),
                    )
                    .await?;
                Ok(updated)
            },
        )
        .await?;
        Ok(InboxEditResult {
            item: item_dto(&item),
        })
    }

    pub(super) async fn cancel_command(
        &self,
        params: InboxCancelParams,
    ) -> Result<InboxCancelResult, InboxError> {
        self.authorize(&params.session_id, &params.client_id, params.lease_epoch)
            .await?;
        let (_session, settings) = self.session_and_settings(&params.session_id).await?;
        let current = self
            .repositories
            .inbox
            .get(&params.session_id, &params.item_id)
            .await?
            .ok_or_else(|| InboxError::NotFound(params.item_id.clone()))?;
        if current.status == InboxStatus::Delivered {
            return Err(InboxError::Conflict("已投递消息不能取消".to_owned()));
        }
        if current.status == InboxStatus::Cancelled {
            return Ok(InboxCancelResult {
                item: item_dto(&current),
            });
        }
        let now = self.clock.now_ms();
        let session_id = params.session_id.clone();
        let item = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<InboxItem, InboxError> {
                let cancelled = repos
                    .inbox
                    .cancel(&session_id, &params.item_id, now)
                    .await?
                    .ok_or_else(|| InboxError::Conflict("消息已不在 pending".to_owned()))?;
                repos
                    .events
                    .append_event(
                        &session_id,
                        EventKind::InboxCancelled,
                        json!({ event_payload::ITEM_ID: cancelled.id }),
                    )
                    .await?;
                repos
                    .inbox
                    .prune_terminal(&session_id, settings.inbox.max_terminal_items)
                    .await?;
                Ok(cancelled)
            },
        )
        .await?;
        Ok(InboxCancelResult {
            item: item_dto(&item),
        })
    }

    pub(super) async fn steer_command(
        &self,
        params: InboxSteerParams,
    ) -> Result<InboxSteerResult, InboxError> {
        self.authorize(&params.session_id, &params.client_id, params.lease_epoch)
            .await?;
        let current = self
            .repositories
            .inbox
            .get(&params.session_id, &params.item_id)
            .await?
            .ok_or_else(|| InboxError::NotFound(params.item_id.clone()))?;
        if current.status != InboxStatus::Pending {
            return Err(InboxError::Conflict("仅 pending 消息可 steer".to_owned()));
        }
        if current.delivery == InboxDelivery::Steer {
            return Ok(InboxSteerResult {
                item: item_dto(&current),
            });
        }
        let now = self.clock.now_ms();
        let session_id = params.session_id.clone();
        let item = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<InboxItem, InboxError> {
                let updated = repos
                    .inbox
                    .set_delivery(&session_id, &params.item_id, InboxDelivery::Steer, now)
                    .await?
                    .ok_or_else(|| InboxError::Conflict("消息已不在 pending".to_owned()))?;
                repos
                    .events
                    .append_event(
                        &session_id,
                        EventKind::InboxUpdated,
                        json!({
                            event_payload::ITEM_ID: updated.id,
                                event_payload::ACTION: ACTION_STEERED,
                        }),
                    )
                    .await?;
                repos
                    .session_runner
                    .mark_wake(&session_id, WakeSource::Inbox, now)
                    .await?;
                Ok(updated)
            },
        )
        .await?;
        self.session_runner
            .request_wake(&session_id, WakeSource::Inbox);
        Ok(InboxSteerResult {
            item: item_dto(&item),
        })
    }

    pub(super) async fn reorder_command(
        &self,
        params: InboxReorderParams,
    ) -> Result<InboxReorderResult, InboxError> {
        self.authorize(&params.session_id, &params.client_id, params.lease_epoch)
            .await?;
        let now = self.clock.now_ms();
        let session_id = params.session_id.clone();
        let items = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<Vec<InboxItem>, InboxError> {
                let items = repos
                    .inbox
                    .reorder(&session_id, &params.item_ids, now)
                    .await
                    .map_err(|error| match error {
                        StoreError::InvalidData(message) => InboxError::InvalidArguments(message),
                        other => InboxError::Store(other),
                    })?;
                repos
                    .events
                    .append_event(
                        &session_id,
                        EventKind::InboxUpdated,
                        json!({
                            event_payload::ACTION: ACTION_REORDERED,
                            event_payload::ORDER: params.item_ids,
                        }),
                    )
                    .await?;
                Ok(items)
            },
        )
        .await?;
        Ok(InboxReorderResult {
            items: items.iter().map(item_dto).collect(),
        })
    }
}
