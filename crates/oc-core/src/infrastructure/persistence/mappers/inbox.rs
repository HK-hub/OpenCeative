//! Inbox 实体与领域对象双向映射。

use sea_orm::ActiveValue;

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    InboxDelivery, InboxItem, InboxPause, InboxPauseReason, InboxPriority, InboxStatus,
};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn inbox_to_domain(
    model: entities::session_inbox::Model,
) -> Result<InboxItem, StoreError> {
    let delivery = InboxDelivery::parse(&model.delivery).ok_or_else(|| {
        StoreError::InvalidData(format!("未知 inbox 投递模式：{}", model.delivery))
    })?;
    let priority = InboxPriority::parse(&model.priority)
        .ok_or_else(|| StoreError::InvalidData(format!("未知 inbox 优先级：{}", model.priority)))?;
    let status = InboxStatus::parse(&model.status)
        .ok_or_else(|| StoreError::InvalidData(format!("未知 inbox 状态：{}", model.status)))?;
    let attachments = serde_json::from_str(&model.attachments_json)?;
    Ok(InboxItem {
        id: model.id,
        session_id: model.session_id,
        seq: to_u64(model.seq),
        delivery,
        priority,
        status,
        position: model.position,
        content: model.content,
        attachments,
        client_request_id: model.client_request_id,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
        delivered_message_id: model.delivered_message_id,
        delivered_turn_id: model.delivered_turn_id,
        delivered_at_ms: model.delivered_at_ms.map(to_u64),
        cancelled_at_ms: model.cancelled_at_ms.map(to_u64),
    })
}

pub(crate) fn inbox_to_active_model(
    item: &InboxItem,
) -> Result<entities::session_inbox::ActiveModel, StoreError> {
    let attachments_json = serde_json::to_string(&item.attachments)?;
    Ok(entities::session_inbox::ActiveModel {
        id: ActiveValue::Set(item.id.clone()),
        session_id: ActiveValue::Set(item.session_id.clone()),
        seq: ActiveValue::Set(to_i64(item.seq)),
        delivery: ActiveValue::Set(item.delivery.as_str().to_owned()),
        priority: ActiveValue::Set(item.priority.as_str().to_owned()),
        status: ActiveValue::Set(item.status.as_str().to_owned()),
        position: ActiveValue::Set(item.position),
        content: ActiveValue::Set(item.content.clone()),
        attachments_json: ActiveValue::Set(attachments_json),
        client_request_id: ActiveValue::Set(item.client_request_id.clone()),
        created_at_ms: ActiveValue::Set(to_i64(item.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(item.updated_at_ms)),
        delivered_message_id: ActiveValue::Set(item.delivered_message_id.clone()),
        delivered_turn_id: ActiveValue::Set(item.delivered_turn_id.clone()),
        delivered_at_ms: ActiveValue::Set(item.delivered_at_ms.map(to_i64)),
        cancelled_at_ms: ActiveValue::Set(item.cancelled_at_ms.map(to_i64)),
    })
}

pub(crate) fn inbox_pause_to_domain(
    model: entities::session_inbox_state::Model,
) -> Result<Option<InboxPause>, StoreError> {
    let Some(raw_reason) = model.paused_reason else {
        return Ok(None);
    };
    let Some(reason) = InboxPauseReason::parse(&raw_reason) else {
        return Err(StoreError::InvalidData(format!(
            "未知 inbox 暂停原因：{raw_reason}"
        )));
    };
    let paused_at_ms = model
        .paused_at_ms
        .map(to_u64)
        .ok_or_else(|| StoreError::InvalidData("inbox 暂停状态缺少 paused_at_ms".to_owned()))?;
    Ok(Some(InboxPause {
        reason,
        paused_at_ms,
    }))
}
