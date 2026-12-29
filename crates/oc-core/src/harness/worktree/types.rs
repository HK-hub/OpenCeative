//! Worktree 领域值对象、请求与持久化结果。

use std::path::PathBuf;

const STATUS_ACTIVE: &str = "active";
const STATUS_KEPT: &str = "kept";
const STATUS_REMOVED: &str = "removed";

/// Worktree 注册状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeStatus {
    /// 活跃，可被任务使用。
    Active,
    /// 已保留（不自动清理，仍可被任务使用）。
    Kept,
    /// 已移除（保留审计记录）。
    Removed,
}

impl WorktreeStatus {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => STATUS_ACTIVE,
            Self::Kept => STATUS_KEPT,
            Self::Removed => STATUS_REMOVED,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            STATUS_ACTIVE => Some(Self::Active),
            STATUS_KEPT => Some(Self::Kept),
            STATUS_REMOVED => Some(Self::Removed),
            _ => None,
        }
    }

    /// 是否仍可用于任务执行。
    pub fn is_usable(self) -> bool {
        matches!(self, Self::Active | Self::Kept)
    }
}

/// 持久化 worktree 记录；`(repo_root, name)` 唯一。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeRecord {
    /// 记录标识。
    pub id: String,
    /// worktree 名称（slug）。
    pub name: String,
    /// 发起创建的任务板会话标识。
    pub board_session_id: String,
    /// 仓库根目录（规范化字符串）。
    pub repo_root: String,
    /// 检出目录绝对路径。
    pub path: String,
    /// 创建的 Git 分支名。
    pub branch: String,
    /// 创建时使用的基础引用（例如 `HEAD`）。
    pub base_branch: String,
    /// 创建时解析出的基础提交 SHA（用于判断领先提交）。
    pub base_commit: String,
    /// 绑定的任务标识。
    pub task_id: Option<String>,
    /// 当前状态。
    pub status: WorktreeStatus,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// 创建 worktree（可选绑定任务）的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateWorktreeRequest {
    /// 用于发现仓库根的工作目录（通常为会话 cwd）。
    pub cwd: PathBuf,
    /// 任务板会话标识（绑定任务时的作用域）。
    pub board_session_id: String,
    /// worktree 名称。
    pub name: String,
    /// 可选绑定任务标识；绑定不改变任务状态。
    pub task_id: Option<String>,
}

/// 移除 worktree 的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveWorktreeRequest {
    /// 用于发现仓库根的工作目录。
    pub cwd: PathBuf,
    /// worktree 名称。
    pub name: String,
    /// 是否允许丢弃未提交文件与未合并提交（默认 false）。
    pub discard_changes: bool,
}

/// 保留 worktree 的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeepWorktreeRequest {
    /// 用于发现仓库根的工作目录。
    pub cwd: PathBuf,
    /// worktree 名称。
    pub name: String,
}

/// 保存 worktree 记录的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeSaveOutcome {
    /// 已创建或重新激活已移除记录。
    Saved(WorktreeRecord),
    /// 同仓库已存在活跃或保留记录。
    Duplicate(WorktreeRecord),
}

/// 合并 worktree 分支到当前仓库分支的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeWorktreeRequest {
    /// 用于发现仓库根的工作目录。
    pub cwd: PathBuf,
    /// worktree 名称。
    pub name: String,
}

/// 合并结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeWorktreeOutcome {
    /// 最新 worktree 记录。
    pub record: WorktreeRecord,
    /// 是否产生新的合并提交。
    pub merged: bool,
    /// 合并后的 HEAD 提交。
    pub commit: Option<String>,
}

/// 创建 Pull Request 的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateWorktreePrRequest {
    /// 用于发现仓库根的工作目录。
    pub cwd: PathBuf,
    /// worktree 名称。
    pub name: String,
    /// PR 标题。
    pub title: String,
    /// PR 正文。
    pub body: String,
    /// 目标基础分支；`None` 使用 worktree 记录的基础分支。
    pub base_branch: Option<String>,
}

/// Pull Request 创建结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreePrOutcome {
    /// worktree 记录。
    pub record: WorktreeRecord,
    /// PR URL。
    pub url: String,
}

/// 清理 worktree 的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupWorktreesRequest {
    /// 用于发现仓库根的工作目录。
    pub cwd: PathBuf,
}

/// 清理结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CleanupWorktreesOutcome {
    /// 已移除的 worktree 名称。
    pub removed: Vec<String>,
    /// 因脏工作区、占用或 kept 状态跳过的名称。
    pub skipped: Vec<String>,
}
