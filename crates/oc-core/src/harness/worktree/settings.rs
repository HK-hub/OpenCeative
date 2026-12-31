//! Worktree 配置：管理工具开关与 Git/GitHub CLI 超时。

use serde::{Deserialize, Serialize};

/// 默认启用 worktree 管理工具。
pub const DEFAULT_WORKTREE_ENABLED: bool = true;
/// Git 命令默认超时（毫秒）。
pub const DEFAULT_WORKTREE_GIT_TIMEOUT_MS: u64 = 60_000;
/// Git 命令最小超时（毫秒）。
pub const MIN_WORKTREE_GIT_TIMEOUT_MS: u64 = 1_000;
/// Git 命令最大超时（毫秒）。
pub const MAX_WORKTREE_GIT_TIMEOUT_MS: u64 = 600_000;
/// GitHub CLI 默认超时（毫秒）。
pub const DEFAULT_WORKTREE_GH_TIMEOUT_MS: u64 = 60_000;
/// GitHub CLI 最小超时（毫秒）。
pub const MIN_WORKTREE_GH_TIMEOUT_MS: u64 = 1_000;
/// GitHub CLI 最大超时（毫秒）。
pub const MAX_WORKTREE_GH_TIMEOUT_MS: u64 = 600_000;

/// Worktree 运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeSettings {
    /// 是否注册 worktree 管理工具（create/remove/keep）。
    pub enabled: bool,
    /// Git 命令超时（毫秒）。
    pub git_timeout_ms: u64,
    /// GitHub CLI 超时（毫秒）。
    pub gh_timeout_ms: u64,
}

impl Default for WorktreeSettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_WORKTREE_ENABLED,
            git_timeout_ms: DEFAULT_WORKTREE_GIT_TIMEOUT_MS,
            gh_timeout_ms: DEFAULT_WORKTREE_GH_TIMEOUT_MS,
        }
    }
}

impl WorktreeSettings {
    /// 校验超时范围；非法配置在启动/热重载时拒绝。
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_WORKTREE_GIT_TIMEOUT_MS..=MAX_WORKTREE_GIT_TIMEOUT_MS)
            .contains(&self.git_timeout_ms)
        {
            return Err(format!(
                "worktree.git_timeout_ms 必须在 {MIN_WORKTREE_GIT_TIMEOUT_MS}..={MAX_WORKTREE_GIT_TIMEOUT_MS} 范围内"
            ));
        }
        if !(MIN_WORKTREE_GH_TIMEOUT_MS..=MAX_WORKTREE_GH_TIMEOUT_MS).contains(&self.gh_timeout_ms)
        {
            return Err(format!(
                "worktree.gh_timeout_ms 必须在 {MIN_WORKTREE_GH_TIMEOUT_MS}..={MAX_WORKTREE_GH_TIMEOUT_MS} 范围内"
            ));
        }
        Ok(())
    }
}
