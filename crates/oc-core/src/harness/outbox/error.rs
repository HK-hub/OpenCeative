//! Outbox 投递错误类型。

use crate::domain::error::StoreError;

/// Outbox 投递器错误。
#[derive(Debug, thiserror::Error)]
pub enum OutboxError {
    /// Outbox 仓储读写失败。
    #[error("Outbox 存储失败：{0}")]
    Store(#[from] StoreError),
    /// Outbox 设置校验失败。
    #[error("Outbox 设置无效：{0}")]
    InvalidSettings(String),
}
