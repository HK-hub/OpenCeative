//! Inbox 服务共享辅助：事件写入、暂停策略与协议 DTO 映射。

use oc_protocol::{EventKind, InboxItem as InboxItemDto, InboxPause as InboxPauseDto};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::{
    InboxDelivery, InboxItem, InboxPause, InboxPauseReason, InboxPriority, InboxStatus,
    Repositories,
};

use super::super::error::InboxError;

/// `inbox.updated` 事件动作：编辑消息。
pub(super) const ACTION_EDITED: &str = "edited";
/// `inbox.updated` 事件动作：切换为 Steer。
pub(super) const ACTION_STEERED: &str = "steered";
/// `inbox.updated` 事件动作：重排顺序。
pub(super) const ACTION_REORDERED: &str = "reordered";
/// `inbox.updated` 事件动作：立即发送。
pub(super) const ACTION_SEND_NOW: &str = "send_now";

pub(super) fn map_delivery(delivery: oc_protocol::InboxDelivery) -> InboxDelivery {
    match delivery {
        oc_protocol::InboxDelivery::Queue => InboxDelivery::Queue,
        oc_protocol::InboxDelivery::Steer => InboxDelivery::Steer,
    }
}

pub(super) fn map_enqueue_store_error(error: StoreError) -> InboxError {
    match error {
        StoreError::InvalidData(message) if message.contains("上限") => {
            InboxError::Conflict(message)
        }
        StoreError::InvalidData(message) => InboxError::InvalidArguments(message),
        other => InboxError::Store(other),
    }
}

pub(super) async fn append_enqueued_event(
    repos: &Repositories,
    item: &InboxItem,
) -> Result<(), InboxError> {
    repos
        .events
        .append_event(
            &item.session_id,
            EventKind::InboxEnqueued,
            json!({
                event_payload::ITEM_ID: item.id,
                event_payload::DELIVERY: item.delivery.as_str(),
                event_payload::PRIORITY: item.priority.as_str(),
                event_payload::POSITION: item.position,
                event_payload::CLIENT_REQUEST_ID: item.client_request_id,
            }),
        )
        .await?;
    Ok(())
}

pub(super) async fn append_resumed_event(
    repos: &Repositories,
    session_id: &str,
    pending_count: u64,
) -> Result<(), InboxError> {
    repos
        .events
        .append_event(
            session_id,
            EventKind::InboxResumed,
            json!({ event_payload::PENDING_COUNT: pending_count }),
        )
        .await?;
    Ok(())
}

/// 在已开启的事务仓储内按条件暂停自动推进：有 pending 且无 Immediate。
pub(crate) async fn pause_inbox_if_needed(
    repos: &Repositories,
    session_id: &str,
    reason: InboxPauseReason,
    now_ms: u64,
) -> Result<bool, StoreError> {
    let count = repos.inbox.count_pending(session_id).await?;
    if count == 0 || repos.inbox.has_immediate_pending(session_id).await? {
        return Ok(false);
    }
    let existing = repos.inbox.inbox_state(session_id).await?;
    if existing
        .as_ref()
        .is_some_and(|pause| pause.reason == reason)
    {
        return Ok(false);
    }
    repos.inbox.set_paused(session_id, reason, now_ms).await?;
    repos
        .events
        .append_event(
            session_id,
            EventKind::InboxPaused,
            json!({
                event_payload::REASON: reason.as_str(),
                event_payload::PENDING_COUNT: count,
            }),
        )
        .await?;
    Ok(true)
}

pub(super) fn item_dto(item: &InboxItem) -> InboxItemDto {
    InboxItemDto {
        id: item.id.clone(),
        session_id: item.session_id.clone(),
        seq: item.seq,
        delivery: match item.delivery {
            InboxDelivery::Queue => oc_protocol::InboxDelivery::Queue,
            InboxDelivery::Steer => oc_protocol::InboxDelivery::Steer,
        },
        priority: match item.priority {
            InboxPriority::Normal => oc_protocol::InboxPriority::Normal,
            InboxPriority::Immediate => oc_protocol::InboxPriority::Immediate,
        },
        status: match item.status {
            InboxStatus::Pending => oc_protocol::InboxStatus::Pending,
            InboxStatus::Delivered => oc_protocol::InboxStatus::Delivered,
            InboxStatus::Cancelled => oc_protocol::InboxStatus::Cancelled,
        },
        position: item.position,
        content: item.content.clone(),
        attachments: item.attachments.clone(),
        client_request_id: item.client_request_id.clone(),
        created_at_ms: item.created_at_ms,
        updated_at_ms: item.updated_at_ms,
        delivered_message_id: item.delivered_message_id.clone(),
        delivered_turn_id: item.delivered_turn_id.clone(),
        delivered_at_ms: item.delivered_at_ms,
        cancelled_at_ms: item.cancelled_at_ms,
    }
}

pub(super) fn pause_dto(pause: &InboxPause) -> InboxPauseDto {
    InboxPauseDto {
        reason: pause.reason.as_str().to_owned(),
        paused_at_ms: pause.paused_at_ms,
    }
}
