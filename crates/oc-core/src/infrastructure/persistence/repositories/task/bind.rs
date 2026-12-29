//! 任务与 worktree 绑定事务实现：仅 pending 可绑定，绑定/清除不改任务状态。

use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, TransactionTrait};

use crate::domain::error::StoreError;
use crate::harness::tasks::{TaskBindOutcome, TaskBindWorktreeRequest, TaskItem, TaskStatus};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::{entities, mappers};

use super::super::helpers::now_ms;
use super::{load_board, reload_task};

pub(super) async fn bind_worktree(
    db: &SqliteConn,
    request: &TaskBindWorktreeRequest,
) -> Result<TaskBindOutcome, StoreError> {
    let tx = db.begin().await?;
    let tasks = load_board(&tx, &request.board_session_id).await?;
    let Some(task) = tasks.iter().find(|task| task.id == request.task_id) else {
        tx.commit().await?;
        return Ok(TaskBindOutcome::NotFound);
    };
    if let Some(outcome) = precheck_bind(task, &request.worktree_name) {
        tx.commit().await?;
        return Ok(outcome);
    }
    let outcome = apply_bind(&tx, task, &request.worktree_name).await?;
    tx.commit().await?;
    Ok(outcome)
}

fn precheck_bind(task: &TaskItem, worktree_name: &str) -> Option<TaskBindOutcome> {
    if task.worktree.as_deref() == Some(worktree_name) {
        return Some(TaskBindOutcome::Bound(task.clone()));
    }
    if task.worktree.is_some() {
        return Some(TaskBindOutcome::AlreadyBound(task.clone()));
    }
    if task.status != TaskStatus::Pending {
        return Some(TaskBindOutcome::NotPending(task.clone()));
    }
    None
}

async fn apply_bind(
    tx: &DatabaseTransaction,
    task: &TaskItem,
    worktree_name: &str,
) -> Result<TaskBindOutcome, StoreError> {
    let next_revision = task.revision.saturating_add(1);
    let now = now_ms();
    let result = entities::task::Entity::update_many()
        .col_expr(
            entities::task::Column::Worktree,
            Expr::value(Some(worktree_name.to_owned())),
        )
        .col_expr(
            entities::task::Column::Revision,
            Expr::value(mappers::to_i64(next_revision)),
        )
        .col_expr(
            entities::task::Column::UpdatedAtMs,
            Expr::value(mappers::to_i64(now)),
        )
        .filter(entities::task::Column::Id.eq(&task.id))
        .filter(entities::task::Column::SessionId.eq(&task.session_id))
        .filter(entities::task::Column::Revision.eq(mappers::to_i64(task.revision)))
        .filter(entities::task::Column::Status.eq(TaskStatus::Pending.as_str()))
        .exec(tx)
        .await?;
    if result.rows_affected != 1 {
        let current = reload_task(tx, &task.session_id, &task.id)
            .await?
            .unwrap_or_else(|| task.clone());
        return Ok(TaskBindOutcome::NotPending(current));
    }
    let updated = TaskItem {
        worktree: Some(worktree_name.to_owned()),
        revision: next_revision,
        updated_at_ms: now,
        ..task.clone()
    };
    Ok(TaskBindOutcome::Bound(updated))
}

pub(super) async fn clear_worktree_if_pending(
    db: &SqliteConn,
    board_session_id: &str,
    task_id: &str,
    worktree_name: &str,
) -> Result<Option<TaskItem>, StoreError> {
    let tx = db.begin().await?;
    let tasks = load_board(&tx, board_session_id).await?;
    let Some(task) = tasks.iter().find(|task| task.id == task_id) else {
        tx.commit().await?;
        return Ok(None);
    };
    if task.status != TaskStatus::Pending || task.worktree.as_deref() != Some(worktree_name) {
        tx.commit().await?;
        return Ok(None);
    }
    let next_revision = task.revision.saturating_add(1);
    let now = now_ms();
    let result = entities::task::Entity::update_many()
        .col_expr(
            entities::task::Column::Worktree,
            Expr::value(Option::<String>::None),
        )
        .col_expr(
            entities::task::Column::Revision,
            Expr::value(mappers::to_i64(next_revision)),
        )
        .col_expr(
            entities::task::Column::UpdatedAtMs,
            Expr::value(mappers::to_i64(now)),
        )
        .filter(entities::task::Column::Id.eq(&task.id))
        .filter(entities::task::Column::SessionId.eq(board_session_id))
        .filter(entities::task::Column::Revision.eq(mappers::to_i64(task.revision)))
        .exec(&tx)
        .await?;
    if result.rows_affected != 1 {
        tx.commit().await?;
        return Ok(None);
    }
    let updated = TaskItem {
        worktree: None,
        revision: next_revision,
        updated_at_ms: now,
        ..task.clone()
    };
    tx.commit().await?;
    Ok(Some(updated))
}
