//! 限流 Provider 装饰器：在每次逻辑调用前申请全部维度许可。

use std::sync::Arc;

use crate::harness::execution::CancelToken;
use crate::harness::provider::{
    ChatProvider, ChatRequest, ModelCapabilities, ProviderError, ProviderFuture, ProviderProtocol,
    ProviderStream, TokenCount,
};

use super::super::keys::{ProviderIdentity, RateLimitDimension, RateLimitKey, rate_limit_keys};
use super::port::RateLimiter;

/// 限流装饰器；仅对 `ChatProvider` 调用做准入，不改变请求与事件流语义。
pub struct RateLimitedProvider {
    inner: Arc<dyn ChatProvider>,
    limiter: Arc<dyn RateLimiter>,
    dimensions: Vec<RateLimitDimension>,
    identity: ProviderIdentity,
}

impl RateLimitedProvider {
    /// 使用内部 Provider、限流器、维度与身份标签创建装饰器。
    pub fn new(
        inner: Arc<dyn ChatProvider>,
        limiter: Arc<dyn RateLimiter>,
        dimensions: Vec<RateLimitDimension>,
        identity: ProviderIdentity,
    ) -> Self {
        Self {
            inner,
            limiter,
            dimensions,
            identity,
        }
    }

    fn keys_for(&self, model: &str) -> Vec<RateLimitKey> {
        rate_limit_keys(&self.dimensions, &self.identity, model)
    }
}

impl ChatProvider for RateLimitedProvider {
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
            let keys = self.keys_for(&request.model);
            self.limiter.acquire(&keys, cancel.clone()).await?;
            self.inner.stream(request, cancel).await
        })
    }
}
