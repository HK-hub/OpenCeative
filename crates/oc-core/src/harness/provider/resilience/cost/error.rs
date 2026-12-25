//! 成本账本端口错误类型。

use crate::domain::error::StoreError;

/// 成本账本读写错误。
#[derive(Debug, thiserror::Error)]
pub enum CostError {
    /// 持久化账本失败。
    #[error("成本账本存储错误：{0}")]
    Store(#[from] StoreError),
}

/// 成本账本异步结果类型。
pub type CostFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;
