//! Worktree 只读查询协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 单个 worktree 的只读快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorktreeDto {
    /// 记录标识。
    pub id: String,
    /// worktree 名称（slug）。
    pub name: String,
    /// 仓库根目录（规范化绝对路径）。
    pub repo_root: String,
    /// worktree 检出目录（绝对路径）。
    pub path: String,
    /// 创建的 Git 分支名。
    pub branch: String,
    /// 创建时使用的基础引用。
    pub base_branch: String,
    /// 绑定的任务标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// 记录状态（`active` / `kept` / `removed`）。
    pub status: String,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `worktree.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorktreeListParams {
    /// 目标会话标识（使用其 cwd 定位仓库根）。
    pub session_id: String,
}

/// `worktree.list` 结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorktreeListResult {
    /// 当前仓库根下的 worktree 记录（按更新时间倒序）。
    pub worktrees: Vec<WorktreeDto>,
}
