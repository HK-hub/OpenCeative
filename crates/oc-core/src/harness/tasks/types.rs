//! 任务领域值对象：状态、任务条目、流转校验。

use super::error::TaskError;

const STATUS_PENDING: &str = "pending";
const STATUS_IN_PROGRESS: &str = "in_progress";
const STATUS_COMPLETED: &str = "completed";

/// 任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskStatus {
    /// 待开始。
    Pending,
    /// 进行中。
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

/// 已持久化的任务。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskItem {
    /// 任务标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 标题。
    pub subject: String,
    /// 描述。
    pub description: String,
    /// 状态。
    pub status: TaskStatus,
    /// 依赖的任务标识（全部完成后才能开始）。
    pub blocked_by: Vec<String>,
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

/// 校验状态流转：进入 `in_progress` / `completed` 前所有依赖必须已完成。
pub fn ensure_transition(
    task: &TaskItem,
    tasks: &[TaskItem],
    next: TaskStatus,
) -> Result<(), TaskError> {
    if next == TaskStatus::Pending {
        return Err(TaskError::InvalidTransition {
            from: task.status,
            to: next,
        });
    }
    if next == task.status {
        return Ok(());
    }
    let missing: Vec<String> = task
        .blocked_by
        .iter()
        .filter(|id| {
            tasks
                .iter()
                .find(|candidate| &candidate.id == *id)
                .is_none_or(|candidate| candidate.status != TaskStatus::Completed)
        })
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Err(TaskError::Blocked {
            id: task.id.clone(),
            missing,
        });
    }
    Ok(())
}
