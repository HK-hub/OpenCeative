//! Provider 故障注入装饰器：限流、5xx、超时、流中断与挂起取消。

use std::sync::Arc;

use futures_util::{StreamExt, stream};
use tokio::sync::Notify;

use oc_core::harness::{
    CancelToken, ChatProvider, ChatRequest, ModelCapabilities, ProviderError, ProviderFuture,
    ProviderStream, TokenCount,
};

use crate::injector::{FaultInjector, Trigger};

/// 注入的流中断错误消息（不包含请求内容或凭据）。
const INJECTED_STREAM_ABORT: &str = "注入的流中断";

/// Provider 故障脚本。
#[derive(Debug, Clone)]
pub enum ProviderFault {
    /// 发起请求前直接返回指定错误（429、5xx、超时、过载、取消等）。
    Error(ProviderError),
    /// 透传前 `events` 个成功事件后返回 [`ProviderError::StreamAborted`]。
    AbortStreamAfter {
        /// 中断前允许透传的事件数量。
        events: usize,
    },
    /// 请求挂起直到取消信号置位，随后返回 [`ProviderError::Cancelled`]。
    Hang,
}

impl ProviderFault {
    /// 429 限流错误，可选建议等待毫秒数。
    #[must_use]
    pub fn rate_limited(retry_after_ms: Option<u64>) -> Self {
        Self::Error(ProviderError::RateLimited { retry_after_ms })
    }

    /// 529 过载错误（首次尝试计数从 1 开始）。
    #[must_use]
    pub fn overloaded(retry_after_ms: Option<u64>) -> Self {
        Self::Error(ProviderError::Overloaded {
            retry_after_ms,
            attempts: 1,
        })
    }

    /// 请求超时错误。
    #[must_use]
    pub fn timeout() -> Self {
        Self::Error(ProviderError::Timeout("注入的 Provider 超时".to_owned()))
    }

    /// 取消错误。
    #[must_use]
    pub fn cancelled() -> Self {
        Self::Error(ProviderError::Cancelled)
    }

    /// 指定 HTTP 状态码错误（例如 502/503）。
    #[must_use]
    pub fn http_status(status: u16, message: impl Into<String>) -> Self {
        Self::Error(ProviderError::HttpStatus {
            status,
            message: message.into(),
        })
    }
}

/// 包装任意 [`ChatProvider`] 并按触发规则注入故障。
pub struct FaultInjectingProvider {
    inner: Arc<dyn ChatProvider>,
    injector: FaultInjector,
    fault: ProviderFault,
    entered: Notify,
}

impl FaultInjectingProvider {
    /// 使用内部 Provider、触发规则与故障脚本创建装饰器。
    #[must_use]
    pub fn new(inner: Arc<dyn ChatProvider>, trigger: Trigger, fault: ProviderFault) -> Self {
        Self {
            inner,
            injector: FaultInjector::new(trigger),
            fault,
            entered: Notify::new(),
        }
    }

    /// 等待一次故障命中：命中故障规则时在返回错误/挂起/包装流前触发。
    ///
    /// 测试先等待该通知再发送取消信号或断言，避免固定 `sleep` 竞态。
    pub async fn entered(&self) {
        self.entered.notified().await;
    }

    /// 返回故障门控（调用与注入计数）。
    #[must_use]
    pub fn injector(&self) -> &FaultInjector {
        &self.injector
    }
}

impl ChatProvider for FaultInjectingProvider {
    fn capabilities(&self, model: &str) -> ModelCapabilities {
        self.inner.capabilities(model)
    }

    fn is_configured(&self) -> bool {
        self.inner.is_configured()
    }

    fn count_tokens(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, ProviderError>> {
        self.inner.count_tokens(request, cancel)
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            if !self.injector.should_inject() {
                return self.inner.stream(request, cancel).await;
            }
            self.entered.notify_one();
            match &self.fault {
                ProviderFault::Error(error) => Err(error.clone()),
                ProviderFault::Hang => {
                    let already_cancelled = *cancel.borrow();
                    let mut cancel = cancel;
                    if !already_cancelled {
                        let _ = cancel.wait_for(|cancelled| *cancelled).await;
                    }
                    Err(ProviderError::Cancelled)
                }
                ProviderFault::AbortStreamAfter { events } => {
                    let inner = self.inner.stream(request, cancel).await?;
                    Ok(abort_after(inner, *events))
                }
            }
        })
    }
}

fn abort_after(inner: ProviderStream, limit: usize) -> ProviderStream {
    struct State {
        inner: ProviderStream,
        limit: usize,
        yielded: usize,
        finished: bool,
    }

    let initial = State {
        inner,
        limit,
        yielded: 0,
        finished: false,
    };
    Box::pin(stream::unfold(initial, |mut state| async move {
        if state.finished {
            return None;
        }
        if state.yielded >= state.limit {
            state.finished = true;
            return Some((
                Err(ProviderError::StreamAborted(
                    INJECTED_STREAM_ABORT.to_owned(),
                )),
                state,
            ));
        }
        match state.inner.next().await {
            Some(Ok(event)) => {
                state.yielded = state.yielded.saturating_add(1);
                Some((Ok(event), state))
            }
            Some(Err(error)) => {
                state.finished = true;
                Some((Err(error), state))
            }
            None => None,
        }
    }))
}
