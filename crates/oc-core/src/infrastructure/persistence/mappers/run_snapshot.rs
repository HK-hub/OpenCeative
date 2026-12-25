//! 运行快照实体与领域值对象双向映射。

use crate::domain::error::StoreError;
use crate::domain::models::{RUN_SNAPSHOT_VERSION, RunSnapshot};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u32, to_u64};

pub(crate) fn run_snapshot_to_domain(
    model: entities::run_snapshot::Model,
) -> Result<RunSnapshot, StoreError> {
    let version = to_u32(model.version);
    if version != RUN_SNAPSHOT_VERSION {
        return Err(StoreError::UnsupportedSnapshotVersion {
            found: version,
            supported: RUN_SNAPSHOT_VERSION,
        });
    }
    let pending_tool_calls = serde_json::from_str(&model.pending_tool_calls_json)?;
    Ok(RunSnapshot {
        version,
        run_id: model.run_id,
        session_id: model.session_id,
        turn_id: model.turn_id,
        phase: model.phase,
        model_calls: to_u32(model.model_calls),
        tool_calls: to_u32(model.tool_calls),
        total_tokens: to_u64(model.total_tokens),
        output_tokens: to_u64(model.output_tokens),
        cost_micros: to_u64(model.cost_micros),
        pending_tool_calls,
        completed: model.completed,
        failure_reason: model.failure_reason,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn run_snapshot_to_model(
    snapshot: RunSnapshot,
    existing_created_at_ms: Option<i64>,
) -> Result<entities::run_snapshot::ActiveModel, StoreError> {
    let pending = serde_json::to_string(&snapshot.pending_tool_calls)?;
    let created_at_ms = existing_created_at_ms.unwrap_or_else(|| to_i64(snapshot.created_at_ms));
    Ok(entities::run_snapshot::ActiveModel {
        run_id: sea_orm::ActiveValue::Set(snapshot.run_id),
        version: sea_orm::ActiveValue::Set(to_i64(u64::from(snapshot.version))),
        session_id: sea_orm::ActiveValue::Set(snapshot.session_id),
        turn_id: sea_orm::ActiveValue::Set(snapshot.turn_id),
        phase: sea_orm::ActiveValue::Set(snapshot.phase),
        model_calls: sea_orm::ActiveValue::Set(to_i64(u64::from(snapshot.model_calls))),
        tool_calls: sea_orm::ActiveValue::Set(to_i64(u64::from(snapshot.tool_calls))),
        total_tokens: sea_orm::ActiveValue::Set(to_i64(snapshot.total_tokens)),
        output_tokens: sea_orm::ActiveValue::Set(to_i64(snapshot.output_tokens)),
        cost_micros: sea_orm::ActiveValue::Set(to_i64(snapshot.cost_micros)),
        pending_tool_calls_json: sea_orm::ActiveValue::Set(pending),
        completed: sea_orm::ActiveValue::Set(snapshot.completed),
        failure_reason: sea_orm::ActiveValue::Set(snapshot.failure_reason),
        created_at_ms: sea_orm::ActiveValue::Set(created_at_ms),
        updated_at_ms: sea_orm::ActiveValue::Set(to_i64(snapshot.updated_at_ms)),
    })
}
