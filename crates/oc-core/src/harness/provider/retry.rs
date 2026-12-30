//! Provider 重试策略与重试装饰器。
//!
//! 仅对可重试错误（限流/瞬态/网络）进行指数退避 + 确定性抖动；
//! 认证、参数、上下文超限与取消不重试，已产生流式输出后的失败不重试。

use std::sync::Arc;
use std::time::Duration;

use crate::harness::clock::Clock;
use crate::harness::execution::CancelToken;
use crate::harness::provider::{
    ChatProvider, ChatRequest, ModelCapabilities, ProviderError, ProviderFuture, ProviderProtocol,
    ProviderStream, TokenCount,
};

use super::resilience::settings::{
    DEFAULT_RETRY_BASE_DELAY_MS, DEFAULT_RETRY_MAX_ATTEMPTS, DEFAULT_RETRY_MAX_DELAY_MS,
    RetrySettings,
};

const JITTER_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const MAX_BACKOFF_SHIFT: u32 = 16;

/// 重试策略端口。
pub trait RetryPolicy: Send + Sync {
    /// 计算下一次重试前的等待毫秒数；返回 `None` 表示不再重试。
    fn delay_ms(&self, attempt: u32, error: &ProviderError, now_ms: u64) -> Option<u64>;
}

/// 指数退避 + 抖动重试策略。
#[derive(Debug, Clone, Copy)]
pub struct ExponentialBackoffRetry {
    /// 最大重试次数（不含首次请求）。
    pub max_attempts: u32,
    /// 基础退避毫秒数。
    pub base_delay_ms: u64,
    /// 单次最大退避毫秒数。
    pub max_delay_ms: u64,
}

impl Default for ExponentialBackoffRetry {
    fn default() -> Self {
        Self {
            max_attempts: DEFAULT_RETRY_MAX_ATTEMPTS,
            base_delay_ms: DEFAULT_RETRY_BASE_DELAY_MS,
            max_delay_ms: DEFAULT_RETRY_MAX_DELAY_MS,
        }
    }
}

impl ExponentialBackoffRetry {
    /// 从配置中心解析出的重试设置构造策略。
    pub fn from_settings(settings: &RetrySettings) -> Self {
        Self {
            max_attempts: settings.max_attempts,
            base_delay_ms: settings.base_delay_ms,
            max_delay_ms: settings.max_delay_ms,
        }
    }
}

impl RetryPolicy for ExponentialBackoffRetry {
    fn delay_ms(&self, attempt: u32, error: &ProviderError, now_ms: u64) -> Option<u64> {
        if attempt >= self.max_attempts || !error.is_retryable() {
            return None;
        }
        if let Some(retry_after) = error.retry_after_ms() {
            return Some(retry_after.min(self.max_delay_ms));
        }
        let shift = attempt.min(MAX_BACKOFF_SHIFT);
        let ceiling = self
            .base_delay_ms
            .saturating_mul(1u64 << shift)
            .min(self.max_delay_ms);
        let half = ceiling / 2;
        if half == 0 {
            return Some(ceiling);
        }
        let jitter = now_ms
            .wrapping_add(u64::from(attempt))
            .wrapping_mul(JITTER_MULTIPLIER)
            % (half + 1);
        Some((half + jitter).min(self.max_delay_ms))
    }
}

/// 为任意 Provider 增加初始请求重试能力。
pub struct RetryingProvider {
    inner: Arc<dyn ChatProvider>,
    policy: Arc<dyn RetryPolicy>,
    clock: Arc<dyn Clock>,
}

impl RetryingProvider {
    /// 使用内部 Provider、重试策略与时钟创建装饰器。
    pub fn new(
        inner: Arc<dyn ChatProvider>,
        policy: Arc<dyn RetryPolicy>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            inner,
            policy,
            clock,
        }
    }
}

impl ChatProvider for RetryingProvider {
    fn provider_name(&self) -> &str {
        self.inner.provider_name()
    }

    fn protocol(&self) -> Option<ProviderProtocol> {
        self.inner.protocol()
    }

    fn count_tokens(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, ProviderError>> {
        self.inner.count_tokens(request, cancel)
    }

    fn capabilities(&self, model: &str) -> ModelCapabilities {
        self.inner.capabilities(model)
    }

    fn is_configured(&self) -> bool {
        self.inner.is_configured()
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            let mut attempt = 0u32;
            loop {
                if *cancel.borrow() {
                    return Err(ProviderError::Cancelled);
                }
                match self.inner.stream(request.clone(), cancel.clone()).await {
                    Ok(stream) => return Ok(stream),
                    Err(error) => {
                        let Some(delay_ms) =
                            self.policy.delay_ms(attempt, &error, self.clock.now_ms())
                        else {
                            return Err(with_attempts(error, attempt.saturating_add(1)));
                        };
                        if delay_ms > 0 {
                            let mut wait_cancel = cancel.clone();
                            tokio::select! {
                                _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                                _ = wait_cancel.changed() => return Err(ProviderError::Cancelled),
                            }
                        }
                        attempt = attempt.saturating_add(1);
                    }
                }
            }
        })
    }
}

fn with_attempts(error: ProviderError, attempts: u32) -> ProviderError {
    match error {
        ProviderError::Overloaded { retry_after_ms, .. } => ProviderError::Overloaded {
            retry_after_ms,
            attempts,
        },
        other => other,
    }
}
