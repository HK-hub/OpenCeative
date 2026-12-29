//! Worktree 配置：控制 worktree 管理工具是否注册。

use serde::{Deserialize, Serialize};

/// 默认启用 worktree 管理工具。
pub const DEFAULT_WORKTREE_ENABLED: bool = true;

/// Worktree 运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeSettings {
    /// 是否注册 worktree 管理工具（create/remove/keep）。
    pub enabled: bool,
}

impl Default for WorktreeSettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_WORKTREE_ENABLED,
        }
    }
}
