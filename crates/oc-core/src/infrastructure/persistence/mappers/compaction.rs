//! 压缩记录实体与协议值对象双向映射。

use oc_protocol::Compaction;

use super::common::{to_i64, to_u64};
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

pub(crate) fn compaction_to_domain(
    model: entities::compaction::Model,
) -> Result<Compaction, StoreError> {
    let system_snapshot = model
        .system_snapshot_json
        .map(|raw| serde_json::from_str(&raw))
        .transpose()?;
    Ok(Compaction {
        summary: model.summary,
        first_kept_message_id: model.first_kept_message_id,
        tokens_before: to_u64(model.tokens_before),
        system_snapshot,
    })
}

pub(crate) fn compaction_to_model(
    id: String,
    session_id: String,
    compaction: &Compaction,
    source_head_message_id: Option<String>,
    now_ms: u64,
) -> Result<entities::compaction::ActiveModel, StoreError> {
    let system_snapshot_json = compaction
        .system_snapshot
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    Ok(entities::compaction::ActiveModel {
        id: sea_orm::ActiveValue::Set(id),
        session_id: sea_orm::ActiveValue::Set(session_id),
        summary: sea_orm::ActiveValue::Set(compaction.summary.clone()),
        first_kept_message_id: sea_orm::ActiveValue::Set(compaction.first_kept_message_id.clone()),
        tokens_before: sea_orm::ActiveValue::Set(to_i64(compaction.tokens_before)),
        system_snapshot_json: sea_orm::ActiveValue::Set(system_snapshot_json),
        source_head_message_id: sea_orm::ActiveValue::Set(source_head_message_id),
        created_at_ms: sea_orm::ActiveValue::Set(to_i64(now_ms)),
    })
}
