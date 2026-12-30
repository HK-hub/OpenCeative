//! 检查点子系统错误。

use crate::domain::error::StoreError;

/// 检查点操作错误。
#[derive(Debug, thiserror::Error)]
pub enum CheckpointError {
    /// 存储层失败。
    #[error("检查点存储错误：{0}")]
    Store(#[from] StoreError),
    /// 会话不存在。
    #[error("检查点会话不存在：{0}")]
    SessionNotFound(String),
    /// 检查点不存在。
    #[error("检查点不存在：{0}")]
    NotFound(String),
    /// 输入参数或组合无效。
    #[error("检查点参数无效：{0}")]
    InvalidArguments(String),
    /// 会话忙或状态冲突。
    #[error("检查点操作冲突：{0}")]
    Conflict(String),
    /// 检查点功能已关闭。
    #[error("会话检查点功能已关闭")]
    Disabled,
    /// 工作区过于宽泛，拒绝快照。
    #[error("工作区过于宽泛，拒绝创建快照：{0}")]
    TooBroad(String),
    /// 快照预算超限。
    #[error("工作区快照超出预算：{0}")]
    BudgetExceeded(String),
    /// 工作区快照或恢复失败。
    #[error("检查点工作区失败：{0}")]
    Workspace(String),
    /// 检查点操作超时。
    #[error("检查点操作超时（{0}ms）")]
    Timeout(u64),
    /// 配置解析失败。
    #[error("检查点配置解析失败：{0}")]
    Settings(String),
    /// JSON 序列化失败。
    #[error("检查点 JSON 错误：{0}")]
    Json(#[from] serde_json::Error),
}

impl CheckpointError {
    /// 稳定失败码；事件与日志不得携带文件内容或路径。
    pub const fn failure_code(&self) -> &'static str {
        match self {
            Self::Store(_) => "store_error",
            Self::SessionNotFound(_) => "session_not_found",
            Self::NotFound(_) => "checkpoint_not_found",
            Self::InvalidArguments(_) => "invalid_arguments",
            Self::Conflict(_) => "conflict",
            Self::Disabled => "checkpoint_disabled",
            Self::TooBroad(_) => "workspace_too_broad",
            Self::BudgetExceeded(_) => "snapshot_budget_exceeded",
            Self::Workspace(_) => "workspace_error",
            Self::Timeout(_) => "timeout",
            Self::Settings(_) => "settings_error",
            Self::Json(_) => "json_error",
        }
    }
}
