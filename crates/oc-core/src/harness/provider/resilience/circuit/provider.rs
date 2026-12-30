//! 熔断 Provider 装饰器与流式结果观察器。
//!
//! 熔断器只统计可重试失败；认证/参数/上下文错误视为上游可达，不打开电路。

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use futures_util::Stream;

use crate::harness::clock::Clock;
use crate::harness::execution::CancelToken;
use crate::harness::provider::{
    ChatProvider, ChatRequest, ModelCapabilities, ProviderError, ProviderEvent, ProviderFuture,
    ProviderProtocol, ProviderStream, TokenCount,
};

use super::super::keys::{CircuitKey, ProviderIdentity};
use super::port::{CircuitBreaker, CircuitOutcome, CircuitPermit};

/// 熔断装饰器；对逻辑调用与返回事件流的终态记录熔断结果。
pub struct CircuitBreakingProvider {
    inner: Arc<dyn ChatProvider>,
    breaker: Arc<dyn CircuitBreaker>,
    clock: Arc<dyn Clock>,
    identity: ProviderIdentity,
}

impl CircuitBreakingProvider {
    /// 创建熔断装饰器。
    pub fn new(
        inner: Arc<dyn ChatProvider>,
        breaker: Arc<dyn CircuitBreaker>,
        clock: Arc<dyn Clock>,
        identity: ProviderIdentity,
    ) -> Self {
        Self {
            inner,
            breaker,
            clock,
            identity,
        }
    }
}

impl ChatProvider for CircuitBreakingProvider {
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
            let key = CircuitKey::for_model(&self.identity, &request.model);
            let permit = self.breaker.try_acquire(&key, self.clock.now_ms())?;
            let guard =
                CircuitPermitGuard::new(Arc::clone(&self.breaker), Arc::clone(&self.clock), permit);
            match self.inner.stream(request, cancel.clone()).await {
                Ok(stream) => {
                    let observed = CircuitStream {
                        inner: stream,
                        guard: Some(guard),
                    };
                    Ok(Box::pin(observed) as ProviderStream)
                }
                Err(error) => {
                    guard.finish(classify_error(&error));
                    Err(error)
                }
            }
        })
    }
}

struct CircuitStream {
    inner: ProviderStream,
    guard: Option<CircuitPermitGuard>,
}

impl CircuitStream {
    fn finish(&mut self, outcome: CircuitOutcome) {
        if let Some(guard) = self.guard.take() {
            guard.finish(outcome);
        }
    }
}

impl Stream for CircuitStream {
    type Item = Result<ProviderEvent, ProviderError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.as_mut().get_mut();
        match this.inner.as_mut().poll_next(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(Ok(event))) => {
                if matches!(event, ProviderEvent::ResponseCompleted { .. }) {
                    this.finish(CircuitOutcome::Success);
                }
                Poll::Ready(Some(Ok(event)))
            }
            Poll::Ready(Some(Err(error))) => {
                let outcome = classify_error(&error);
                this.finish(outcome);
                Poll::Ready(Some(Err(error)))
            }
            Poll::Ready(None) => {
                this.finish(CircuitOutcome::Success);
                Poll::Ready(None)
            }
        }
    }
}

struct CircuitPermitGuard {
    breaker: Arc<dyn CircuitBreaker>,
    clock: Arc<dyn Clock>,
    permit: Option<CircuitPermit>,
}

impl CircuitPermitGuard {
    fn new(breaker: Arc<dyn CircuitBreaker>, clock: Arc<dyn Clock>, permit: CircuitPermit) -> Self {
        Self {
            breaker,
            clock,
            permit: Some(permit),
        }
    }

    fn finish(mut self, outcome: CircuitOutcome) {
        if let Some(permit) = self.permit.take() {
            self.breaker.record(permit, outcome, self.clock.now_ms());
        }
    }
}

impl Drop for CircuitPermitGuard {
    fn drop(&mut self) {
        if let Some(permit) = self.permit.take() {
            self.breaker
                .record(permit, CircuitOutcome::Cancelled, self.clock.now_ms());
        }
    }
}

fn classify_error(error: &ProviderError) -> CircuitOutcome {
    match error {
        ProviderError::Cancelled => CircuitOutcome::Cancelled,
        ProviderError::CircuitOpen { .. } => CircuitOutcome::Failure,
        _ if error.is_retryable() => CircuitOutcome::Failure,
        _ => CircuitOutcome::Success,
    }
}
