//! 事件触发表实体与领域模型转换。

use crate::harness::event_trigger::EventTrigger;
use crate::infrastructure::persistence::entities::event_trigger;

use super::common::{to_i64, to_u64};

/// 领域模型转 ActiveModel。
pub(crate) fn event_trigger_to_model(trigger: &EventTrigger) -> event_trigger::ActiveModel {
    event_trigger::ActiveModel {
        id: sea_orm::ActiveValue::Set(trigger.id.clone()),
        session_id: sea_orm::ActiveValue::Set(trigger.session_id.clone()),
        name: sea_orm::ActiveValue::Set(trigger.name.clone()),
        event_name: sea_orm::ActiveValue::Set(trigger.event_name.clone()),
        prompt: sea_orm::ActiveValue::Set(trigger.prompt.clone()),
        cooldown_ms: sea_orm::ActiveValue::Set(to_i64(trigger.cooldown_ms)),
        enabled: sea_orm::ActiveValue::Set(trigger.enabled),
        last_fired_at_ms: sea_orm::ActiveValue::Set(trigger.last_fired_at_ms.map(to_i64)),
        created_at_ms: sea_orm::ActiveValue::Set(to_i64(trigger.created_at_ms)),
        updated_at_ms: sea_orm::ActiveValue::Set(to_i64(trigger.updated_at_ms)),
    }
}

/// 实体模型转领域模型。
pub(crate) fn event_trigger_to_domain(
    model: event_trigger::Model,
) -> Result<EventTrigger, crate::domain::error::StoreError> {
    Ok(EventTrigger {
        id: model.id,
        session_id: model.session_id,
        name: model.name,
        event_name: model.event_name,
        prompt: model.prompt,
        cooldown_ms: to_u64(model.cooldown_ms),
        enabled: model.enabled,
        last_fired_at_ms: model.last_fired_at_ms.map(to_u64),
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}
