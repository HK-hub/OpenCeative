//! Provider 重试策略与重试装饰器。
//!
//! 仅对可重试错误（限流/瞬态/网络）进行指数退避 + 确定性抖动；
//! 认证、参数、上下文超限与取消不重试，已产生流式输出后的失败不重试。

use std::sync::Arc;
use std::time::Duration;

use crate::harness::clock::Clock;
use crate::harness::execution::CancelToken;
use crate::harness::provider::{
    ChatProvider, ChatRequest, ModelCapabilities, ProviderError, ProviderFuture, ProviderStream,
};

const DEFAULT_MAX_ATTEMPTS: u32 = 4;
const DEFAULT_BASE_DELAY_MS: u64 = 500;
const DEFAULT_MAX_DELAY_MS: u64 = 8_000;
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
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            base_delay_ms: DEFAULT_BASE_DELAY_MS,
            max_delay_ms: DEFAULT_MAX_DELAY_MS,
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
                            return Err(error);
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use futures_util::stream;

    use super::{ExponentialBackoffRetry, RetryPolicy, RetryingProvider};
    use crate::harness::clock::ManualClock;
    use crate::harness::execution::CancelToken;
    use crate::harness::provider::{
        ChatProvider, ChatRequest, MockProvider, ProviderError, ProviderEvent, ProviderFuture,
        ProviderStream,
    };

    struct FlakyProvider {
        failures: u32,
        calls: AtomicU32,
    }

    impl ChatProvider for FlakyProvider {
        fn stream(
            &self,
            request: ChatRequest,
            _cancel: CancelToken,
        ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
            Box::pin(async move {
                let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
                if call <= self.failures {
                    return Err(ProviderError::Http("timeout".to_owned()));
                }
                let events: Vec<Result<ProviderEvent, ProviderError>> = vec![
                    Ok(ProviderEvent::ResponseStarted {
                        model: request.model,
                    }),
                    Ok(ProviderEvent::TextDelta("ok".to_owned())),
                    Ok(ProviderEvent::ResponseCompleted {
                        finish_reason: None,
                    }),
                ];
                Ok(Box::pin(stream::iter(events)) as ProviderStream)
            })
        }
    }

    #[test]
    fn retry_policy_retries_only_retryable_errors_and_respects_retry_after() {
        let policy = ExponentialBackoffRetry::default();
        assert!(
            policy
                .delay_ms(0, &ProviderError::Http("timeout".to_owned()), 1)
                .is_some()
        );
        assert!(
            policy
                .delay_ms(0, &ProviderError::Auth("bad key".to_owned()), 1)
                .is_none()
        );
        assert_eq!(
            policy.delay_ms(
                0,
                &ProviderError::RateLimited {
                    retry_after_ms: Some(250)
                },
                1
            ),
            Some(250)
        );
        assert!(
            policy
                .delay_ms(4, &ProviderError::Http("timeout".to_owned()), 1)
                .is_none()
        );
    }

    #[tokio::test]
    async fn retrying_provider_retries_transient_error_and_succeeds() {
        let flaky = Arc::new(FlakyProvider {
            failures: 1,
            calls: AtomicU32::new(0),
        });
        let retrying = RetryingProvider::new(
            Arc::clone(&flaky) as Arc<dyn ChatProvider>,
            Arc::new(ExponentialBackoffRetry {
                max_attempts: 2,
                base_delay_ms: 0,
                max_delay_ms: 0,
            }),
            Arc::new(ManualClock::new(0)),
        );
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let response = retrying
            .complete(
                ChatRequest {
                    model: "mock".to_owned(),
                    messages: Vec::new(),
                    tools: Vec::new(),
                },
                cancel_rx,
            )
            .await
            .expect("重试后成功");
        assert_eq!(response.content.as_deref(), Some("ok"));
        assert_eq!(flaky.calls.load(Ordering::SeqCst), 2);

        let exhausted = MockProvider::new(Vec::new());
        let retrying = RetryingProvider::new(
            Arc::new(exhausted) as Arc<dyn ChatProvider>,
            Arc::new(ExponentialBackoffRetry::default()),
            Arc::new(ManualClock::new(0)),
        );
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        assert!(
            retrying
                .complete(
                    ChatRequest {
                        model: "mock".to_owned(),
                        messages: Vec::new(),
                        tools: Vec::new(),
                    },
                    cancel_rx,
                )
                .await
                .is_err()
        );
    }
}
