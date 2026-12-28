//! 任务实体与领域值对象双向映射。

use crate::domain::error::StoreError;
use crate::harness::tasks::{TaskItem, TaskStatus};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn task_to_domain(model: entities::task::Model) -> Result<TaskItem, StoreError> {
    Ok(TaskItem {
        id: model.id,
        session_id: model.session_id,
        subject: model.subject,
        description: model.description,
        status: TaskStatus::parse(&model.status)
            .ok_or_else(|| StoreError::InvalidData(format!("未知任务状态：{}", model.status)))?,
        blocked_by: serde_json::from_str(&model.blocked_by_json)?,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn task_to_model(task: &TaskItem) -> Result<entities::task::ActiveModel, StoreError> {
    use sea_orm::ActiveValue;
    Ok(entities::task::ActiveModel {
        id: ActiveValue::Set(task.id.clone()),
        session_id: ActiveValue::Set(task.session_id.clone()),
        subject: ActiveValue::Set(task.subject.clone()),
        description: ActiveValue::Set(task.description.clone()),
        status: ActiveValue::Set(task.status.as_str().to_owned()),
        blocked_by_json: ActiveValue::Set(serde_json::to_string(&task.blocked_by)?),
        created_at_ms: ActiveValue::Set(to_i64(task.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(task.updated_at_ms)),
    })
}
