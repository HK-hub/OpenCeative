//! Outbox 实体与领域对象映射。

use crate::domain::error::StoreError;
use crate::domain::models::OutboxEvent;
use crate::infrastructure::persistence::entities;

use super::common::{to_u32, to_u64};

pub(crate) fn outbox_event_to_domain(
    model: entities::outbox_event::Model,
) -> Result<OutboxEvent, StoreError> {
    if model.attempts < 0 {
        return Err(StoreError::InvalidData(format!(
            "Outbox 事件 attempts 为负数：{}",
            model.attempts
        )));
    }
    Ok(OutboxEvent {
        id: model.id,
        topic: model.topic,
        payload: serde_json::from_str(&model.payload_json)?,
        created_at_ms: to_u64(model.created_at_ms),
        attempts: to_u32(i64::from(model.attempts)),
        available_at_ms: to_u64(model.available_at_ms),
        last_error: model.last_error,
        dispatched_at_ms: model.dispatched_at_ms.map(to_u64),
        dead_at_ms: model.dead_at_ms.map(to_u64),
    })
}
