//! 任务领域值对象：状态、负责人、任务条目、认领与状态流转请求/结果。

use super::error::TaskError;

const STATUS_PENDING: &str = "pending";
const STATUS_IN_PROGRESS: &str = "in_progress";
const STATUS_COMPLETED: &str = "completed";

/// 新创建任务的初始 revision。
pub const INITIAL_TASK_REVISION: u64 = 1;

/// 任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskStatus {
    /// 待认领/待开始。
    Pending,
    /// 已被某 owner 认领并执行中。
    InProgress,
    /// 已完成。
    Completed,
}

impl TaskStatus {
    /// 稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => STATUS_PENDING,
            Self::InProgress => STATUS_IN_PROGRESS,
            Self::Completed => STATUS_COMPLETED,
        }
    }

    /// 解析状态字符串。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            STATUS_PENDING => Some(Self::Pending),
            STATUS_IN_PROGRESS => Some(Self::InProgress),
            STATUS_COMPLETED => Some(Self::Completed),
            _ => None,
        }
    }
}

/// 任务负责人身份：`session_id` 用于权限判定，`name` 用于展示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskOwner {
    /// 负责人会话标识。
    pub session_id: String,
    /// 负责人展示名称（teammate 名称或 lead 标签）。
    pub name: Option<String>,
}

impl TaskOwner {
    /// 以会话标识与可选名称创建负责人。
    pub fn new(session_id: impl Into<String>, name: Option<String>) -> Self {
        Self {
            session_id: session_id.into(),
            name,
        }
    }

    /// 返回展示名称；名称为空时回退会话标识。
    pub fn label(&self) -> &str {
        self.name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(&self.session_id)
    }
}

/// 已持久化的任务。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskItem {
    /// 任务标识。
    pub id: String,
    /// 所属会话（任务板标识）。
    pub session_id: String,
    /// 标题。
    pub subject: String,
    /// 描述。
    pub description: String,
    /// 状态。
    pub status: TaskStatus,
    /// 当前负责人；未认领时为 `None`。
    pub owner: Option<TaskOwner>,
    /// 绑定的 worktree 名称；`None` 表示在主工作区执行。
    pub worktree: Option<String>,
    /// 依赖的任务标识（全部完成后才能开始）。
    pub blocked_by: Vec<String>,
    /// 乐观并发版本号：创建为 1，每次状态/owner 变更 +1。
    pub revision: u64,
    /// 创建时间（毫秒）。
    pub created_at_ms: u64,
    /// 最近更新时间（毫秒）。
    pub updated_at_ms: u64,
}

/// 创建任务的草稿。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDraft {
    /// 标题。
    pub subject: String,
    /// 描述。
    pub description: String,
    /// 依赖的任务标识。
    pub blocked_by: Vec<String>,
}

/// 认领任务请求：`task_id` 为 `None` 时自动领取下一个可认领任务。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskClaimRequest {
    /// 目标任务板所属会话。
    pub board_session_id: String,
    /// 指定任务标识；`None` 表示扫描任务板自动认领。
    pub task_id: Option<String>,
    /// 认领者身份。
    pub owner: TaskOwner,
    /// 仅指定任务时生效的乐观并发版本校验。
    pub expected_revision: Option<u64>,
}

/// 认领结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskClaimOutcome {
    /// 认领成功，返回更新后的任务。
    Claimed(TaskItem),
    /// 自动认领模式下没有可认领任务。
    NoAvailableTask,
    /// 指定任务不存在。
    NotFound,
    /// `expected_revision` 与当前版本不一致。
    RevisionConflict {
        /// 当前任务快照。
        current: TaskItem,
    },
    /// 任务已被其他 owner 拥有。
    AlreadyOwned {
        /// 当前任务快照。
        task: TaskItem,
    },
    /// 任务不是 `pending` 状态。
    NotPending {
        /// 当前任务快照。
        task: TaskItem,
    },
    /// 任务仍被未完成依赖阻塞。
    Blocked {
        /// 当前任务快照。
        task: TaskItem,
        /// 未完成的依赖任务标识。
        missing: Vec<String>,
    },
    /// 认领者名下已有其他未完成任务。
    OwnerBusy {
        /// 当前任务快照。
        task: TaskItem,
    },
}

/// 任务状态流转请求（CAS）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskUpdateRequest {
    /// 目标任务板所属会话。
    pub board_session_id: String,
    /// 目标任务标识。
    pub task_id: String,
    /// 目标状态。
    pub status: TaskStatus,
    /// 操作者身份（owner 或 lead）。
    pub actor: TaskOwner,
    /// 调用方读取到的任务版本。
    pub expected_revision: u64,
}

/// 任务状态流转结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatusOutcome {
    /// 更新成功。
    Updated(TaskItem),
    /// 任务不存在。
    NotFound,
    /// `expected_revision` 与当前版本不一致。
    RevisionConflict {
        /// 当前任务快照。
        current: TaskItem,
    },
    /// 非法状态流转。
    InvalidTransition {
        /// 当前状态。
        from: TaskStatus,
        /// 目标状态。
        to: TaskStatus,
    },
    /// 操作者既不是任务 owner 也不是团队 lead。
    NotOwner {
        /// 当前任务快照。
        task: TaskItem,
    },
    /// 依赖未完成导致无法推进。
    Blocked {
        /// 当前任务快照。
        task: TaskItem,
        /// 未完成的依赖任务标识。
        missing: Vec<String>,
    },
    /// 操作者名下已有其他未完成任务（仅 pending→in_progress）。
    OwnerBusy {
        /// 当前任务快照。
        task: TaskItem,
    },
}

/// 通过校验后的状态流转计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskTransition {
    /// 目标状态。
    pub status: TaskStatus,
    /// 目标 owner（`None` 表示释放/清空）。
    pub owner: Option<TaskOwner>,
}

/// 绑定 worktree 的请求（仅允许 pending 任务）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskBindWorktreeRequest {
    /// 目标任务板所在会话。
    pub board_session_id: String,
    /// 目标任务标识。
    pub task_id: String,
    /// 绑定的 worktree 名称。
    pub worktree_name: String,
}

/// 绑定 worktree 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskBindOutcome {
    /// 绑定成功或已绑定同一 worktree。
    Bound(TaskItem),
    /// 任务不存在。
    NotFound,
    /// 任务不是 pending 状态。
    NotPending(TaskItem),
    /// 任务已绑定其他 worktree。
    AlreadyBound(TaskItem),
}

/// 校验草稿：标题非空、依赖不重复且不指向自身未知值（存在性由调用方用现有任务校验）。
pub fn validate_draft(draft: &TaskDraft) -> Result<(), TaskError> {
    if draft.subject.trim().is_empty() {
        return Err(TaskError::EmptySubject);
    }
    let mut seen = std::collections::BTreeSet::new();
    for dependency in &draft.blocked_by {
        if dependency.trim().is_empty() {
            return Err(TaskError::UnknownDependency(dependency.clone()));
        }
        if !seen.insert(dependency) {
            return Err(TaskError::DuplicateDependency(dependency.clone()));
        }
    }
    Ok(())
}

/// 校验依赖是否全部存在于当前会话任务集中。
pub fn ensure_dependencies_exist(
    draft: &TaskDraft,
    existing: &[TaskItem],
) -> Result<(), TaskError> {
    for dependency in &draft.blocked_by {
        if !existing.iter().any(|task| &task.id == dependency) {
            return Err(TaskError::UnknownDependency(dependency.clone()));
        }
    }
    Ok(())
}
