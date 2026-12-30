//! 会话级待办清单协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 待办事项状态。
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    /// 尚未开始。
    #[default]
    Pending,
    /// 正在进行。
    InProgress,
    /// 已完成。
    Completed,
}

impl TodoStatus {
    /// 稳定的配置/数据库字符串值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
        }
    }

    /// 从稳定字符串解析状态。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending" => Some(Self::Pending),
            "in_progress" => Some(Self::InProgress),
            "completed" => Some(Self::Completed),
            _ => None,
        }
    }
}

/// 一条待办事项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TodoItem {
    /// 待办内容。
    pub content: String,
    /// 当前状态。
    #[serde(default)]
    pub status: TodoStatus,
    /// 进行中的进行时描述（用于 UI 展示与进度提示）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_form: Option<String>,
}

/// `todo.list` 返回的当前会话待办清单。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TodoListResult {
    /// 按写入顺序排列的待办事项。
    pub items: Vec<TodoItem>,
}
