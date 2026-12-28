//! 任务认领事务内实现：指定任务 CAS 认领与扫描下一个可执行任务。

use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter};

use crate::domain::error::StoreError;
use crate::harness::tasks::{
    ClaimRejection, TaskClaimOutcome, TaskClaimRequest, TaskItem, TaskStatus, busy_task,
    check_claim, is_claimable,
};
use crate::infrastructure::persistence::{entities, mappers};

use super::super::helpers::now_ms;
use super::reload_task;

pub(super) async fn claim_in_tx(
    tx: &DatabaseTransaction,
    request: &TaskClaimRequest,
    tasks: &[TaskItem],
) -> Result<TaskClaimOutcome, StoreError> {
    match &request.task_id {
        Some(task_id) => claim_specific(tx, request, tasks, task_id.trim()).await,
        None => claim_next(tx, request, tasks).await,
    }
}

async fn claim_specific(
    tx: &DatabaseTransaction,
    request: &TaskClaimRequest,
    tasks: &[TaskItem],
    task_id: &str,
) -> Result<TaskClaimOutcome, StoreError> {
    let Some(index) = tasks.iter().position(|task| task.id == task_id) else {
        return Ok(TaskClaimOutcome::NotFound);
    };
    let task = &tasks[index];
    match check_claim(task, tasks, &request.owner, request.expected_revision) {
        Ok(()) => claim_task(tx, task, request).await,
        Err(rejection) => Ok(claim_rejection_outcome(task, rejection)),
    }
}

async fn claim_next(
    tx: &DatabaseTransaction,
    request: &TaskClaimRequest,
    tasks: &[TaskItem],
) -> Result<TaskClaimOutcome, StoreError> {
    if let Some(busy) = busy_task(&request.owner.session_id, tasks, None) {
        return Ok(TaskClaimOutcome::OwnerBusy { task: busy.clone() });
    }
    for task in tasks.iter().filter(|task| is_claimable(task, tasks)) {
        if let TaskClaimOutcome::Claimed(claimed) = claim_task(tx, task, request).await? {
            return Ok(TaskClaimOutcome::Claimed(claimed));
        }
    }
    Ok(TaskClaimOutcome::NoAvailableTask)
}

async fn claim_task(
    tx: &DatabaseTransaction,
    task: &TaskItem,
    request: &TaskClaimRequest,
) -> Result<TaskClaimOutcome, StoreError> {
    let next_revision = task.revision.saturating_add(1);
    let now = now_ms();
    let result = entities::task::Entity::update_many()
        .col_expr(
            entities::task::Column::Status,
            Expr::value(TaskStatus::InProgress.as_str()),
        )
        .col_expr(
            entities::task::Column::OwnerSessionId,
            Expr::value(Some(request.owner.session_id.clone())),
        )
        .col_expr(
            entities::task::Column::OwnerName,
            Expr::value(request.owner.name.clone()),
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
        .filter(entities::task::Column::SessionId.eq(&request.board_session_id))
        .filter(entities::task::Column::Status.eq(TaskStatus::Pending.as_str()))
        .filter(entities::task::Column::Revision.eq(mappers::to_i64(task.revision)))
        .exec(tx)
        .await?;
    if result.rows_affected != 1 {
        let current = reload_task(tx, &request.board_session_id, &task.id)
            .await?
            .unwrap_or_else(|| task.clone());
        return Ok(TaskClaimOutcome::RevisionConflict { current });
    }
    Ok(TaskClaimOutcome::Claimed(claimed_task(
        task,
        request,
        next_revision,
        now,
    )))
}

fn claimed_task(task: &TaskItem, request: &TaskClaimRequest, revision: u64, now: u64) -> TaskItem {
    TaskItem {
        status: TaskStatus::InProgress,
        owner: Some(request.owner.clone()),
        revision,
        updated_at_ms: now,
        ..task.clone()
    }
}

fn claim_rejection_outcome(task: &TaskItem, rejection: ClaimRejection) -> TaskClaimOutcome {
    match rejection {
        ClaimRejection::RevisionConflict { .. } => TaskClaimOutcome::RevisionConflict {
            current: task.clone(),
        },
        ClaimRejection::AlreadyOwned { .. } => {
            TaskClaimOutcome::AlreadyOwned { task: task.clone() }
        }
        ClaimRejection::NotPending { .. } => TaskClaimOutcome::NotPending { task: task.clone() },
        ClaimRejection::Blocked { missing } => TaskClaimOutcome::Blocked {
            task: task.clone(),
            missing,
        },
        ClaimRejection::OwnerBusy => TaskClaimOutcome::OwnerBusy { task: task.clone() },
    }
}
