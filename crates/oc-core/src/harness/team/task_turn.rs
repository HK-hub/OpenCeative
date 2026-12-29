//! teammate 任务轮次解析：自动认领、worktree 路径解析与 cwd 覆盖。

use std::path::{Path, PathBuf};

use crate::harness::tasks::{TaskClaimOutcome, TaskClaimRequest, TaskItem, TaskOwner, TaskStatus};

use super::error::TeamError;
use super::message;
use super::worker::TeammateWorkerContext;

/// 由任务驱动的 teammate 轮次输入。
pub(super) struct TaskTurn {
    pub(super) task_id: String,
    pub(super) prompt: String,
    pub(super) cwd_override: Option<PathBuf>,
}

/// 任务轮次解析结果。
pub(super) enum TaskTurnOutcome {
    /// 可执行任务轮次（必要时应带 worktree cwd 覆盖）。
    Ready(TaskTurn),
    /// 已认领但 worktree 不可用：保持认领并等待人工处理（不重试、不回退主目录）。
    Unusable { task_id: String },
}

/// 选择下一项任务轮次：优先自动认领，其次恢复通过工具认领的 worktree 任务。
pub(super) async fn next_task_turn(
    ctx: &TeammateWorkerContext,
    last_task_id: Option<&str>,
) -> Result<Option<TaskTurnOutcome>, TeamError> {
    if ctx.runtime.settings.team.auto_claim_tasks
        && let Some(turn) = claim_next_turn(ctx).await?
    {
        return Ok(Some(turn));
    }
    owned_worktree_turn(ctx, last_task_id).await
}

async fn claim_next_turn(
    ctx: &TeammateWorkerContext,
) -> Result<Option<TaskTurnOutcome>, TeamError> {
    let outcome = ctx
        .runtime
        .repositories
        .tasks
        .claim(TaskClaimRequest {
            board_session_id: ctx.team_id.clone(),
            task_id: None,
            owner: TaskOwner::new(ctx.session_id.clone(), Some(ctx.name.clone())),
            expected_revision: None,
        })
        .await?;
    match outcome {
        TaskClaimOutcome::Claimed(task) => Ok(Some(resolve_task_turn(ctx, task).await?)),
        TaskClaimOutcome::NoAvailableTask | TaskClaimOutcome::OwnerBusy { .. } => Ok(None),
        other => {
            tracing::warn!(
                session_id = %ctx.session_id,
                outcome = ?other,
                "teammate 自动认领任务出现意外结果"
            );
            Ok(None)
        }
    }
}

async fn owned_worktree_turn(
    ctx: &TeammateWorkerContext,
    last_task_id: Option<&str>,
) -> Result<Option<TaskTurnOutcome>, TeamError> {
    let tasks = ctx.runtime.repositories.tasks.list(&ctx.team_id).await?;
    let Some(task) = tasks.into_iter().find(|task| {
        task.status == TaskStatus::InProgress
            && task.worktree.is_some()
            && last_task_id != Some(task.id.as_str())
            && task
                .owner
                .as_ref()
                .is_some_and(|owner| owner.session_id == ctx.session_id)
    }) else {
        return Ok(None);
    };
    Ok(Some(resolve_task_turn(ctx, task).await?))
}

async fn resolve_task_turn(
    ctx: &TeammateWorkerContext,
    task: TaskItem,
) -> Result<TaskTurnOutcome, TeamError> {
    let Some(cwd_override) = resolve_worktree_dir(ctx, &task).await? else {
        return Ok(TaskTurnOutcome::Unusable {
            task_id: task.id.clone(),
        });
    };
    Ok(TaskTurnOutcome::Ready(TaskTurn {
        task_id: task.id.clone(),
        prompt: message::claimed_task_prompt(&task),
        cwd_override,
    }))
}

/// 解析任务绑定的 worktree 目录；不可用时 fail closed 并释放认领。
async fn resolve_worktree_dir(
    ctx: &TeammateWorkerContext,
    task: &TaskItem,
) -> Result<Option<Option<PathBuf>>, TeamError> {
    let Some(worktree_name) = task.worktree.as_deref() else {
        return Ok(Some(None));
    };
    let record = ctx
        .runtime
        .repositories
        .worktrees
        .get_by_task(&task.id)
        .await?;
    let usable =
        record.filter(|record| record.status.is_usable() && Path::new(&record.path).is_dir());
    match usable {
        Some(record) => Ok(Some(Some(PathBuf::from(record.path)))),
        None => {
            tracing::warn!(
                session_id = %ctx.session_id,
                task_id = %task.id,
                worktree = %worktree_name,
                "任务绑定的 worktree 不可用，保持认领并跳过执行"
            );
            Ok(None)
        }
    }
}
