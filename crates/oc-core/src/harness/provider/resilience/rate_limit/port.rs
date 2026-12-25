//! 限流端口与无操作实现。

use crate::harness::execution::CancelToken;
use crate::harness::provider::{ProviderError, ProviderFuture};

use super::super::keys::RateLimitKey;

/// Provider 限流端口。
///
/// 调用方传入本次调用需要准入的全部维度 key；实现必须响应取消信号，
/// 并在无法于等待预算内获得许可时返回 [`ProviderError::RateLimited`]。
pub trait RateLimiter: Send + Sync {
    /// 申请全部维度 key 的准入许可。
    fn acquire(
        &self,
        keys: &[RateLimitKey],
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<(), ProviderError>>;
}

/// 无操作限流器；用于禁用限流与测试替身。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopRateLimiter;

impl RateLimiter for NoopRateLimiter {
    fn acquire(
        &self,
        _keys: &[RateLimitKey],
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<(), ProviderError>> {
        Box::pin(async { Ok(()) })
    }
}
