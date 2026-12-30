//! 后台任务实体与领域对象双向映射。

use crate::domain::error::StoreError;
use crate::harness::background::{BackgroundStatus, BackgroundTaskRecord, BackgroundTaskSnapshot};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn background_task_to_domain(
    model: entities::background_task::Model,
) -> Result<BackgroundTaskRecord, StoreError> {
    let status = BackgroundStatus::parse(&model.status)
        .ok_or_else(|| StoreError::InvalidData(format!("未知后台任务状态：{}", model.status)))?;
    Ok(BackgroundTaskRecord {
        snapshot: BackgroundTaskSnapshot {
            id: model.id,
            session_id: model.session_id,
            command: model.command,
            status,
            exit_code: model.exit_code,
            started_at_ms: to_u64(model.started_at_ms),
            finished_at_ms: model.finished_at_ms.map(to_u64),
            total_bytes: to_u64(model.total_bytes),
            output_truncated: model.output_truncated,
        },
        output: model.output,
    })
}

pub(crate) fn background_task_to_model(
    snapshot: &BackgroundTaskSnapshot,
) -> entities::background_task::ActiveModel {
    use sea_orm::ActiveValue;
    entities::background_task::ActiveModel {
        id: ActiveValue::Set(snapshot.id.clone()),
        session_id: ActiveValue::Set(snapshot.session_id.clone()),
        command: ActiveValue::Set(snapshot.command.clone()),
        status: ActiveValue::Set(snapshot.status.as_str().to_owned()),
        exit_code: ActiveValue::Set(snapshot.exit_code),
        started_at_ms: ActiveValue::Set(to_i64(snapshot.started_at_ms)),
        finished_at_ms: ActiveValue::Set(snapshot.finished_at_ms.map(to_i64)),
        total_bytes: ActiveValue::Set(to_i64(snapshot.total_bytes)),
        output_truncated: ActiveValue::Set(snapshot.output_truncated),
        output: ActiveValue::Set(None),
        delivered_at_ms: ActiveValue::Set(None),
    }
}
