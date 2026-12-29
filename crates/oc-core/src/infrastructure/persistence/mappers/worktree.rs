//! Worktree 注册表实体与领域对象双向映射。

use crate::domain::error::StoreError;
use crate::harness::worktree::{WorktreeRecord, WorktreeStatus};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn worktree_record_to_domain(
    model: entities::worktree_record::Model,
) -> Result<WorktreeRecord, StoreError> {
    let status = WorktreeStatus::parse(&model.status)
        .ok_or_else(|| StoreError::InvalidData(format!("未知 worktree 状态：{}", model.status)))?;
    Ok(WorktreeRecord {
        id: model.id,
        name: model.name,
        board_session_id: model.board_session_id,
        repo_root: model.repo_root,
        path: model.path,
        branch: model.branch,
        base_branch: model.base_branch,
        base_commit: model.base_commit,
        task_id: model.task_id,
        status,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn worktree_record_to_model(
    record: &WorktreeRecord,
) -> entities::worktree_record::ActiveModel {
    use sea_orm::ActiveValue;
    entities::worktree_record::ActiveModel {
        id: ActiveValue::Set(record.id.clone()),
        name: ActiveValue::Set(record.name.clone()),
        board_session_id: ActiveValue::Set(record.board_session_id.clone()),
        repo_root: ActiveValue::Set(record.repo_root.clone()),
        path: ActiveValue::Set(record.path.clone()),
        branch: ActiveValue::Set(record.branch.clone()),
        base_branch: ActiveValue::Set(record.base_branch.clone()),
        base_commit: ActiveValue::Set(record.base_commit.clone()),
        task_id: ActiveValue::Set(record.task_id.clone()),
        status: ActiveValue::Set(record.status.as_str().to_owned()),
        created_at_ms: ActiveValue::Set(to_i64(record.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(record.updated_at_ms)),
    }
}
