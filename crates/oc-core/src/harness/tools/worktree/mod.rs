//! Worktree 管理工具类别：`create_worktree` / `remove_worktree` / `keep_worktree`。
//!
//! 三个工具共享 `WorktreeManager` 端口，仅 lead/主会话可用；teammate 与
//! subagent 白名单排除它们，避免越权创建或删除隔离目录与分支。

mod cleanup;
mod create;
mod keep;
mod merge;
mod pr;
mod remove;

pub use cleanup::CleanupWorktreesTool;
pub use create::CreateWorktreeTool;
pub use keep::KeepWorktreeTool;
pub use merge::MergeWorktreeTool;
pub use pr::CreateWorktreePrTool;
pub use remove::RemoveWorktreeTool;

use super::contract::{ToolContext, ToolError};
use crate::harness::worktree::WorktreeError;

const NO_SESSION: &str = "worktree 工具需要会话上下文";

pub(super) fn require_session(context: &ToolContext) -> Result<String, ToolError> {
    context
        .session_id
        .clone()
        .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))
}

pub(super) fn map_worktree_error(error: WorktreeError) -> ToolError {
    match error {
        WorktreeError::Dirty {
            name,
            files,
            commits,
        } => ToolError::InvalidArguments(format!(
            "worktree {name} 存在未提交改动（文件 {files} 个，提交 {commits} 个）；如确认丢弃请设置 discard_changes=true，或使用 keep_worktree 保留"
        )),
        WorktreeError::InUse(name) => {
            ToolError::InvalidArguments(format!("任务正在执行中，不能删除其 worktree：{name}"))
        }
        WorktreeError::Store(message)
        | WorktreeError::Git(message)
        | WorktreeError::NotGitRepository(message) => ToolError::Io(message),
        other => ToolError::InvalidArguments(other.to_string()),
    }
}
