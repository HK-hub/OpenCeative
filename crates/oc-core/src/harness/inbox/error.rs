//! 持久化消息队列错误。

use crate::domain::error::StoreError;

/// Inbox 操作错误。
#[derive(Debug, thiserror::Error)]
pub enum InboxError {
    /// 存储层失败。
    #[error("Inbox 存储错误：{0}")]
    Store(#[from] StoreError),
    /// controller 无效或过期。
    #[error("调用方不持有有效的 controller 租约")]
    Unauthorized,
    /// 会话不存在。
    #[error("Inbox 会话不存在：{0}")]
    SessionNotFound(String),
    /// 消息不存在。
    #[error("Inbox 消息不存在：{0}")]
    NotFound(String),
    /// 状态冲突（非 pending、队列满等）。
    #[error("Inbox 状态冲突：{0}")]
    Conflict(String),
    /// 参数无效。
    #[error("Inbox 参数无效：{0}")]
    InvalidArguments(String),
    /// 配置解析失败。
    #[error("Inbox 配置解析失败：{0}")]
    Settings(String),
}

impl InboxError {
    /// 稳定失败码。
    pub const fn failure_code(&self) -> &'static str {
        match self {
            Self::Store(_) => "store_error",
            Self::Unauthorized => "unauthorized",
            Self::SessionNotFound(_) => "session_not_found",
            Self::NotFound(_) => "item_not_found",
            Self::Conflict(_) => "conflict",
            Self::InvalidArguments(_) => "invalid_arguments",
            Self::Settings(_) => "settings_error",
        }
    }
}
