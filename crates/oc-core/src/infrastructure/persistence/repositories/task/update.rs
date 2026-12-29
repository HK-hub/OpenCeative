//! 任务状态流转与 owner 释放的事务内实现（revision CAS + 权限/依赖校验）。

use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, TransactionTrait};

use crate::domain::error::StoreError;
use crate::harness::tasks::{
    TaskItem, TaskStatus, TaskStatusOutcome, TaskTransition, TaskUpdateRequest,
    TransitionRejection, plan_transition,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::{entities, mappers};

use super::super::helpers::now_ms;
use super::{load_board, reload_task};

pub(super) async fn update_in_tx(
    tx: &DatabaseTransaction,
    request: &TaskUpdateRequest,
    tasks: &[TaskItem],
) -> Result<TaskStatusOutcome, StoreError> {
    let Some(index) = tasks.iter().position(|task| task.id == request.task_id) else {
        return Ok(TaskStatusOutcome::NotFound);
    };
    let task = &tasks[index];
    let is_lead = request.actor.session_id == request.board_session_id;
    let transition = match plan_transition(
        task,
        tasks,
        request.status,
        &request.actor,
        is_lead,
        request.expected_revision,
    ) {
        Ok(transition) => transition,
        Err(rejection) => return Ok(status_rejection_outcome(task, rejection)),
    };
    let next_revision = task.revision.saturating_add(1);
    let now = now_ms();
    let affected = apply_transition_update(
        tx,
        task,
        &request.board_session_id,
        &transition,
        request.expected_revision,
        next_revision,
        now,
    )
    .await?;
    if affected != 1 {
        let current = reload_task(tx, &request.board_session_id, &task.id)
            .await?
            .unwrap_or_else(|| task.clone());
        return Ok(TaskStatusOutcome::RevisionConflict { current });
    }
    Ok(TaskStatusOutcome::Updated(TaskItem {
        status: transition.status,
        owner: transition.owner,
        revision: next_revision,
        updated_at_ms: now,
        ..task.clone()
    }))
}

async fn apply_transition_update(
    tx: &DatabaseTransaction,
    task: &TaskItem,
    board_session_id: &str,
    transition: &TaskTransition,
    expected_revision: u64,
    next_revision: u64,
    now: u64,
) -> Result<u64, StoreError> {
    let owner_session_id = transition
        .owner
        .as_ref()
        .map(|owner| owner.session_id.clone());
    let owner_name = transition
        .owner
        .as_ref()
        .and_then(|owner| owner.name.clone());
    let result = entities::task::Entity::update_many()
        .col_expr(
            entities::task::Column::Status,
            Expr::value(transition.status.as_str()),
        )
        .col_expr(
            entities::task::Column::OwnerSessionId,
            Expr::value(owner_session_id),
        )
        .col_expr(entities::task::Column::OwnerName, Expr::value(owner_name))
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
        .filter(entities::task::Column::Revision.eq(mappers::to_i64(expected_revision)))
        .exec(tx)
        .await?;
    Ok(result.rows_affected)
}

pub(super) async fn release_owned(
    db: &SqliteConn,
    board_session_id: &str,
    owner_session_id: &str,
) -> Result<u64, StoreError> {
    let tx = db.begin().await?;
    let tasks = load_board(&tx, board_session_id).await?;
    let mut released = 0_u64;
    for task in tasks
        .iter()
        .filter(|task| is_releasable(task, owner_session_id))
    {
        if release_one(&tx, task).await? {
            released = released.saturating_add(1);
        }
    }
    tx.commit().await?;
    Ok(released)
}

fn is_releasable(task: &TaskItem, owner_session_id: &str) -> bool {
    task.status == TaskStatus::InProgress
        && task
            .owner
            .as_ref()
            .is_some_and(|owner| owner.session_id == owner_session_id)
}

async fn release_one(tx: &DatabaseTransaction, task: &TaskItem) -> Result<bool, StoreError> {
    let next_revision = task.revision.saturating_add(1);
    let now = now_ms();
    let result = entities::task::Entity::update_many()
        .col_expr(
            entities::task::Column::Status,
            Expr::value(TaskStatus::Pending.as_str()),
        )
        .col_expr(
            entities::task::Column::OwnerSessionId,
            Expr::value(Option::<String>::None),
        )
        .col_expr(
            entities::task::Column::OwnerName,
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
        .filter(entities::task::Column::SessionId.eq(&task.session_id))
        .filter(entities::task::Column::Status.eq(TaskStatus::InProgress.as_str()))
        .filter(entities::task::Column::Revision.eq(mappers::to_i64(task.revision)))
        .exec(tx)
        .await?;
    Ok(result.rows_affected == 1)
}

fn status_rejection_outcome(task: &TaskItem, rejection: TransitionRejection) -> TaskStatusOutcome {
    match rejection {
        TransitionRejection::RevisionConflict { .. } => TaskStatusOutcome::RevisionConflict {
            current: task.clone(),
        },
        TransitionRejection::InvalidTransition { from, to } => {
            TaskStatusOutcome::InvalidTransition { from, to }
        }
        TransitionRejection::NotOwner => TaskStatusOutcome::NotOwner { task: task.clone() },
        TransitionRejection::Blocked { missing } => TaskStatusOutcome::Blocked {
            task: task.clone(),
            missing,
        },
        TransitionRejection::OwnerBusy => TaskStatusOutcome::OwnerBusy { task: task.clone() },
    }
}
