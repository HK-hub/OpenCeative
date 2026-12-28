//! 任务认领与状态流转纯规则：不访问 IO，供仓储事务与白盒测试复用。

use super::types::{TaskItem, TaskOwner, TaskStatus, TaskTransition};

/// 认领被拒绝的原因（仓储负责附加任务快照并映射为 `TaskClaimOutcome`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimRejection {
    /// 版本不匹配。
    RevisionConflict {
        /// 期望版本。
        expected: u64,
        /// 当前版本。
        actual: u64,
    },
    /// 任务已被其他 owner 拥有。
    AlreadyOwned {
        /// 当前 owner 展示名。
        owner: String,
    },
    /// 任务不是 `pending`。
    NotPending {
        /// 当前状态。
        status: TaskStatus,
    },
    /// 仍被未完成依赖阻塞。
    Blocked {
        /// 未完成的依赖任务标识。
        missing: Vec<String>,
    },
    /// 认领者名下已有其他未完成任务。
    OwnerBusy,
}

/// 状态流转被拒绝的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionRejection {
    /// 版本不匹配。
    RevisionConflict {
        /// 期望版本。
        expected: u64,
        /// 当前版本。
        actual: u64,
    },
    /// 非法状态流转。
    InvalidTransition {
        /// 当前状态。
        from: TaskStatus,
        /// 目标状态。
        to: TaskStatus,
    },
    /// 非 owner 且非 lead。
    NotOwner,
    /// 仍被未完成依赖阻塞。
    Blocked {
        /// 未完成的依赖任务标识。
        missing: Vec<String>,
    },
    /// 操作者名下已有其他未完成任务。
    OwnerBusy,
}

/// 返回尚未完成的依赖任务 id（缺失的依赖视为未完成）。
pub fn missing_dependencies(task: &TaskItem, tasks: &[TaskItem]) -> Vec<String> {
    task.blocked_by
        .iter()
        .filter(|id| {
            tasks
                .iter()
                .find(|candidate| &candidate.id == *id)
                .is_none_or(|candidate| candidate.status != TaskStatus::Completed)
        })
        .cloned()
        .collect()
}

/// 判断任务是否可被自动认领：`pending`、无 owner、依赖全部完成。
pub fn is_claimable(task: &TaskItem, tasks: &[TaskItem]) -> bool {
    task.status == TaskStatus::Pending
        && task.owner.is_none()
        && missing_dependencies(task, tasks).is_empty()
}

/// 查找 owner 名下除 `except_id` 外尚未完成的其他任务（单 owner 单活跃任务约束）。
pub fn busy_task<'a>(
    owner_session_id: &str,
    tasks: &'a [TaskItem],
    except_id: Option<&str>,
) -> Option<&'a TaskItem> {
    tasks.iter().find(|task| {
        task.status != TaskStatus::Completed
            && task
                .owner
                .as_ref()
                .is_some_and(|owner| owner.session_id == owner_session_id)
            && except_id.is_none_or(|id| task.id != id)
    })
}

/// 校验认领前置条件：owner/状态/依赖/单活跃任务/版本。
pub fn check_claim(
    task: &TaskItem,
    tasks: &[TaskItem],
    owner: &TaskOwner,
    expected_revision: Option<u64>,
) -> Result<(), ClaimRejection> {
    if let Some(expected) = expected_revision
        && task.revision != expected
    {
        return Err(ClaimRejection::RevisionConflict {
            expected,
            actual: task.revision,
        });
    }
    if let Some(existing) = &task.owner
        && existing.session_id != owner.session_id
    {
        return Err(ClaimRejection::AlreadyOwned {
            owner: existing.label().to_owned(),
        });
    }
    if task.status != TaskStatus::Pending {
        return Err(ClaimRejection::NotPending {
            status: task.status,
        });
    }
    let missing = missing_dependencies(task, tasks);
    if !missing.is_empty() {
        return Err(ClaimRejection::Blocked { missing });
    }
    if busy_task(&owner.session_id, tasks, Some(&task.id)).is_some() {
        return Err(ClaimRejection::OwnerBusy);
    }
    Ok(())
}

/// 校验并规划状态流转（权限、状态机、依赖、单活跃任务、版本）。
pub fn plan_transition(
    task: &TaskItem,
    tasks: &[TaskItem],
    next: TaskStatus,
    actor: &TaskOwner,
    is_lead: bool,
    expected_revision: u64,
) -> Result<TaskTransition, TransitionRejection> {
    if task.revision != expected_revision {
        return Err(TransitionRejection::RevisionConflict {
            expected: expected_revision,
            actual: task.revision,
        });
    }
    let is_owner = task
        .owner
        .as_ref()
        .is_some_and(|owner| owner.session_id == actor.session_id);
    match (task.status, next) {
        (TaskStatus::Pending, TaskStatus::InProgress) => plan_claim_via_update(task, tasks, actor),
        (TaskStatus::InProgress, TaskStatus::Completed) => {
            ensure_owner_or_lead(is_owner, is_lead)?;
            ensure_unblocked(task, tasks)?;
            Ok(TaskTransition {
                status: TaskStatus::Completed,
                owner: task.owner.clone(),
            })
        }
        (TaskStatus::InProgress, TaskStatus::Pending)
        | (TaskStatus::Completed, TaskStatus::Pending) => {
            ensure_owner_or_lead(is_owner, is_lead)?;
            Ok(TaskTransition {
                status: TaskStatus::Pending,
                owner: None,
            })
        }
        (from, to) => Err(TransitionRejection::InvalidTransition { from, to }),
    }
}

fn plan_claim_via_update(
    task: &TaskItem,
    tasks: &[TaskItem],
    actor: &TaskOwner,
) -> Result<TaskTransition, TransitionRejection> {
    if let Some(owner) = &task.owner
        && owner.session_id != actor.session_id
    {
        return Err(TransitionRejection::NotOwner);
    }
    ensure_unblocked(task, tasks)?;
    if busy_task(&actor.session_id, tasks, Some(&task.id)).is_some() {
        return Err(TransitionRejection::OwnerBusy);
    }
    Ok(TaskTransition {
        status: TaskStatus::InProgress,
        owner: Some(actor.clone()),
    })
}

fn ensure_owner_or_lead(is_owner: bool, is_lead: bool) -> Result<(), TransitionRejection> {
    if is_owner || is_lead {
        Ok(())
    } else {
        Err(TransitionRejection::NotOwner)
    }
}

fn ensure_unblocked(task: &TaskItem, tasks: &[TaskItem]) -> Result<(), TransitionRejection> {
    let missing = missing_dependencies(task, tasks);
    if missing.is_empty() {
        Ok(())
    } else {
        Err(TransitionRejection::Blocked { missing })
    }
}
