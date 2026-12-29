//! 任务板管理 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 任务条目 DTO。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskItemDto {
    /// 任务标识。
    pub id: String,
    /// 所属会话（任务板）。
    pub session_id: String,
    /// 标题。
    pub subject: String,
    /// 描述。
    pub description: String,
    /// 状态（pending/in_progress/completed）。
    pub status: String,
    /// 负责人展示名称；未认领时为 `None`。
    pub owner: Option<String>,
    /// 绑定 worktree 名称。
    pub worktree: Option<String>,
    /// 依赖任务标识。
    pub blocked_by: Vec<String>,
    /// 乐观并发版本。
    pub revision: u64,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `task.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskListParams {
    /// 目标任务板会话。
    pub session_id: String,
    /// 可选状态过滤。
    #[serde(default)]
    pub status: Option<String>,
}

/// `task.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskListResult {
    /// 任务条目。
    pub tasks: Vec<TaskItemDto>,
}

/// `task.delete` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskDeleteParams {
    /// 目标任务板会话。
    pub session_id: String,
    /// 任务标识。
    pub id: String,
}

/// `task.delete` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskDeleteResult {
    /// 是否实际删除。
    pub deleted: bool,
}
