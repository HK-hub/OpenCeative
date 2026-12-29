//! Worktree 领域错误。

use crate::domain::error::StoreError;

/// Worktree 生命周期与 Git 操作错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorktreeError {
    /// 名称非法（空、超长、路径分隔符、`.`/`..` 或非法字符）。
    #[error("worktree 名称无效：{0}")]
    InvalidName(String),
    /// 当前目录不是 Git 仓库。
    #[error("当前目录不在 Git 仓库中：{0}")]
    NotGitRepository(String),
    /// Git 命令执行失败或超时。
    #[error("Git 操作失败：{0}")]
    Git(String),
    /// 同仓库已存在活跃或保留的同名 worktree。
    #[error("worktree 已存在：{0}")]
    AlreadyExists(String),
    /// worktree 记录不存在。
    #[error("worktree 不存在：{0}")]
    NotFound(String),
    /// worktree 已被移除。
    #[error("worktree 已被移除：{0}")]
    AlreadyRemoved(String),
    /// 工作区存在未提交文件或领先 base 的提交，默认拒绝删除。
    #[error("worktree {name} 存在未提交改动（文件 {files} 个，提交 {commits} 个）")]
    Dirty {
        /// worktree 名称。
        name: String,
        /// 未提交文件数量（含未跟踪文件）。
        files: u32,
        /// 领先 base commit 的提交数量。
        commits: u32,
    },
    /// 任务正在执行中，不能删除其 worktree。
    #[error("任务正在执行中，不能删除其 worktree：{0}")]
    InUse(String),
    /// 绑定的任务不存在。
    #[error("任务不存在：{0}")]
    TaskNotFound(String),
    /// 只有 pending 任务可以绑定 worktree。
    #[error("只有 pending 任务可以绑定 worktree：{0}")]
    TaskNotPending(String),
    /// 任务已绑定其他 worktree。
    #[error("任务 {task_id} 已绑定 worktree：{worktree}")]
    TaskAlreadyBound {
        /// 任务标识。
        task_id: String,
        /// 已绑定的 worktree 名称。
        worktree: String,
    },
    /// 存储层错误。
    #[error("存储错误：{0}")]
    Store(String),
}

impl From<StoreError> for WorktreeError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.to_string())
    }
}
