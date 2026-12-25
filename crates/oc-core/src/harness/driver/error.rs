//! Turn 协调错误类型。

use crate::domain::error::StoreError;

/// Turn 协调错误。
#[derive(Debug, thiserror::Error)]
pub enum TurnError {
    /// 存储访问失败。
    #[error("存储错误：{0}")]
    Store(#[from] StoreError),
}
