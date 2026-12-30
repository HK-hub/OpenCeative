//! Provider 工厂、注册表与未配置占位实现。

use std::collections::BTreeMap;
use std::sync::Arc;

use super::config::{ProviderConfig, ProviderProtocol};
use super::error::ProviderError;
use super::trait_def::ChatProvider;
use super::types::{ChatRequest, ProviderFuture, ProviderStream};
use crate::harness::execution::CancelToken;

/// Provider 工厂端口。
pub trait ProviderFactory: Send + Sync {
    /// 工厂负责的协议。
    fn protocol(&self) -> ProviderProtocol;
    /// 按配置创建 Provider 实例。
    fn create(&self, config: &ProviderConfig) -> Result<Arc<dyn ChatProvider>, ProviderError>;
}

/// Provider 注册表；按协议动态选择工厂。
#[derive(Default, Clone)]
pub struct ProviderRegistry {
    factories: BTreeMap<ProviderProtocol, Arc<dyn ProviderFactory>>,
}

impl ProviderRegistry {
    /// 创建空注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册内置三种协议工厂。
    pub fn builtin() -> Self {
        let mut registry = Self::new();
        registry.register(Arc::new(super::openai_chat::OpenAiChatFactory));
        registry.register(Arc::new(super::openai_responses::OpenAiResponsesFactory));
        registry.register(Arc::new(super::anthropic::AnthropicMessagesFactory));
        registry
    }

    /// 注册或替换某个协议的工厂。
    pub fn register(&mut self, factory: Arc<dyn ProviderFactory>) {
        self.factories.insert(factory.protocol(), factory);
    }

    /// 按配置创建 Provider。
    pub fn create(&self, config: &ProviderConfig) -> Result<Arc<dyn ChatProvider>, ProviderError> {
        let factory = self.factories.get(&config.protocol).ok_or_else(|| {
            ProviderError::UnsupportedProtocol(config.protocol.as_str().to_owned())
        })?;
        factory.create(config)
    }
}

/// 尚未配置任何模型凭据时的占位 Provider。
#[derive(Debug, Default)]
pub struct UnconfiguredProvider;

impl ChatProvider for UnconfiguredProvider {
    fn provider_name(&self) -> &str {
        "unconfigured"
    }

    fn stream(
        &self,
        _request: ChatRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async { Err(ProviderError::NotConfigured) })
    }

    fn is_configured(&self) -> bool {
        false
    }
}
