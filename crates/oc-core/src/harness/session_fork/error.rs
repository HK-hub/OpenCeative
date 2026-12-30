//! 会话分叉错误。

use crate::config_system::ConfigError;
use crate::domain::error::StoreError;

/// 会话分叉错误。
#[derive(Debug, thiserror::Error)]
pub enum ForkError {
    /// 源会话不存在。
    #[error("源会话不存在：{0}")]
    SourceNotFound(String),
    /// 源会话类型不允许分叉（子代理）。
    #[error("子代理会话不支持分叉：{0}")]
    InvalidSource(String),
    /// 会话有活动 turn 或独占操作。
    #[error("源会话正忙：{0}")]
    Conflict(String),
    /// 边界消息不在活动链或工具调用不闭合。
    #[error("分叉边界无效：{0}")]
    InvalidBoundary(String),
    /// 覆盖参数无效。
    #[error("分叉覆盖参数无效：{0}")]
    InvalidOverride(String),
    /// 新 worktree 准备失败。
    #[error("分叉工作区准备失败：{0}")]
    WorkspaceProvisionFailed(String),
    /// 配置复制或覆盖失败。
    #[error("分叉配置复制失败：{0}")]
    Config(String),
    /// 存储失败。
    #[error("分叉存储错误：{0}")]
    Store(#[from] StoreError),
}

impl From<ConfigError> for ForkError {
    fn from(error: ConfigError) -> Self {
        Self::Config(error.to_string())
    }
}

impl ForkError {
    /// 稳定失败码。
    pub const fn failure_code(&self) -> &'static str {
        match self {
            Self::SourceNotFound(_) => "source_not_found",
            Self::InvalidSource(_) => "invalid_source",
            Self::Conflict(_) => "conflict",
            Self::InvalidBoundary(_) => "invalid_boundary",
            Self::InvalidOverride(_) => "invalid_override",
            Self::WorkspaceProvisionFailed(_) => "workspace_provision_failed",
            Self::Config(_) => "config_error",
            Self::Store(_) => "store_error",
        }
    }
}
