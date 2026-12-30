//! Anthropic Messages API 协议适配器。
//!
//! 将统一 [`ChatRequest`] 映射为 `/v1/messages` 的 `system`/`messages`/
//! `tools` 结构，并把 Anthropic SSE 事件归一化为 [`ProviderEvent`]。

mod request;
mod stream;
mod usage;

use std::fmt;
use std::sync::Arc;

use crate::harness::credentials::ExposeSecret;
use crate::harness::execution::CancelToken;
use crate::harness::provider::sse::sse_provider_stream;
use crate::harness::provider::transport::{
    HttpTransport, ReqwestTransport, collect_limited_text, join_url, request_body, send_json,
};
use crate::harness::provider::{
    ChatProvider, ChatRequest, DEFAULT_PROVIDER_MAX_TOKENS, ProviderConfig, ProviderError,
    ProviderEvent, ProviderFactory, ProviderFuture, ProviderProtocol, ProviderStream, TokenCount,
    TokenCountSource,
};

use request::AnthropicRequest;
use stream::AnthropicParser;

const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
const MESSAGES_PATH: &str = "/v1/messages";
const COUNT_TOKENS_PATH: &str = "/v1/messages/count_tokens";
const TOKEN_COUNT_BODY_LIMIT: usize = 64 * 1024;
const DEFAULT_ANTHROPIC_VERSION: &str = "2023-06-01";
const API_KEY_HEADER: &str = "x-api-key";
const ANTHROPIC_VERSION_HEADER: &str = "anthropic-version";
const CONTENT_TYPE_HEADER: &str = "Content-Type";
const ACCEPT_HEADER: &str = "Accept";
const SSE_CONTENT_TYPE: &str = "text/event-stream";
const JSON_CONTENT_TYPE: &str = "application/json";

/// Anthropic Messages 适配器配置。
#[derive(Clone)]
pub struct AnthropicConfig {
    base_url: String,
    api_key: String,
    max_tokens: u64,
    anthropic_version: String,
    native_web_search: bool,
}

impl fmt::Debug for AnthropicConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AnthropicConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("max_tokens", &self.max_tokens)
            .field("anthropic_version", &self.anthropic_version)
            .field("native_web_search", &self.native_web_search)
            .finish()
    }
}

impl AnthropicConfig {
    /// 使用默认端点创建配置。
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            base_url: DEFAULT_ANTHROPIC_BASE_URL.to_owned(),
            api_key: api_key.into(),
            max_tokens: DEFAULT_PROVIDER_MAX_TOKENS,
            anthropic_version: DEFAULT_ANTHROPIC_VERSION.to_owned(),
            native_web_search: false,
        }
    }

    /// 覆盖 base URL。
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// 覆盖最大输出 token 数。
    pub fn with_max_tokens(mut self, max_tokens: u64) -> Self {
        self.max_tokens = max_tokens;
        self
    }

    /// 启用 Anthropic 原生 Web Search 工具。
    pub fn with_native_web_search(mut self, enabled: bool) -> Self {
        self.native_web_search = enabled;
        self
    }

    fn validate(&self) -> Result<(), ProviderError> {
        if self.base_url.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "Anthropic base_url 不能为空".to_owned(),
            ));
        }
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "Anthropic api_key 不能为空".to_owned(),
            ));
        }
        if self.max_tokens == 0 {
            return Err(ProviderError::InvalidRequest(
                "Anthropic max_tokens 必须大于 0".to_owned(),
            ));
        }
        Ok(())
    }

    fn endpoint(&self) -> String {
        join_url(&self.base_url, MESSAGES_PATH)
    }

    fn count_tokens_endpoint(&self) -> String {
        join_url(&self.base_url, COUNT_TOKENS_PATH)
    }
}

/// Anthropic Messages Provider 适配器。
pub struct AnthropicMessagesProvider {
    transport: Arc<dyn HttpTransport>,
    config: AnthropicConfig,
}

impl AnthropicMessagesProvider {
    /// 使用默认 reqwest 传输创建适配器。
    pub fn new(config: AnthropicConfig) -> Result<Self, ProviderError> {
        let transport: Arc<dyn HttpTransport> = Arc::new(
            ReqwestTransport::new()
                .map_err(|error| ProviderError::Http(error.message().to_owned()))?,
        );
        Self::with_transport(config, transport)
    }

    /// 使用自定义 HTTP 传输创建适配器。
    pub fn with_transport(
        config: AnthropicConfig,
        transport: Arc<dyn HttpTransport>,
    ) -> Result<Self, ProviderError> {
        config.validate()?;
        Ok(Self { transport, config })
    }
}

impl ChatProvider for AnthropicMessagesProvider {
    fn provider_name(&self) -> &str {
        "anthropic_messages"
    }

    fn protocol(&self) -> Option<ProviderProtocol> {
        Some(ProviderProtocol::AnthropicMessages)
    }

    fn count_tokens(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, ProviderError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            let wire_request = AnthropicRequest::from_chat_request(
                &request,
                request.max_output_tokens.unwrap_or(self.config.max_tokens),
                self.config.native_web_search,
            )?;
            let body = wire_request.count_tokens_body()?;
            let headers = vec![
                (API_KEY_HEADER.to_owned(), self.config.api_key.clone()),
                (
                    ANTHROPIC_VERSION_HEADER.to_owned(),
                    self.config.anthropic_version.clone(),
                ),
                (ACCEPT_HEADER.to_owned(), JSON_CONTENT_TYPE.to_owned()),
                (CONTENT_TYPE_HEADER.to_owned(), JSON_CONTENT_TYPE.to_owned()),
            ];
            let response = send_json(
                self.transport.as_ref(),
                &self.config.count_tokens_endpoint(),
                headers,
                &body,
                cancel,
            )
            .await?;
            let text = collect_limited_text(response.body, TOKEN_COUNT_BODY_LIMIT).await;
            let parsed: AnthropicTokenCount = serde_json::from_str(&text).map_err(|error| {
                ProviderError::Protocol(format!("Anthropic token count 响应解析失败：{error}"))
            })?;
            Ok(TokenCount {
                input_tokens: parsed.input_tokens,
                source: TokenCountSource::ProviderApi,
            })
        })
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            if request.model.trim().is_empty() {
                return Err(ProviderError::Protocol("模型标识不能为空".to_owned()));
            }
            let wire_request = AnthropicRequest::from_chat_request(
                &request,
                request.max_output_tokens.unwrap_or(self.config.max_tokens),
                self.config.native_web_search,
            )?;
            let body = request_body(&wire_request)?;
            let headers = vec![
                (API_KEY_HEADER.to_owned(), self.config.api_key.clone()),
                (
                    ANTHROPIC_VERSION_HEADER.to_owned(),
                    self.config.anthropic_version.clone(),
                ),
                (ACCEPT_HEADER.to_owned(), SSE_CONTENT_TYPE.to_owned()),
                (CONTENT_TYPE_HEADER.to_owned(), JSON_CONTENT_TYPE.to_owned()),
            ];
            let response = send_json(
                self.transport.as_ref(),
                &self.config.endpoint(),
                headers,
                &body,
                cancel.clone(),
            )
            .await?;
            let initial = vec![ProviderEvent::ResponseStarted {
                model: request.model,
            }];
            Ok(sse_provider_stream(
                response.body,
                AnthropicParser::default(),
                cancel,
                initial,
            ))
        })
    }
}

#[derive(Debug, serde::Deserialize)]
struct AnthropicTokenCount {
    input_tokens: u64,
}

/// Provider 工厂：按 [`ProviderConfig`] 创建 Anthropic Messages 适配器。
pub(crate) struct AnthropicMessagesFactory;

impl ProviderFactory for AnthropicMessagesFactory {
    fn protocol(&self) -> ProviderProtocol {
        ProviderProtocol::AnthropicMessages
    }

    fn create(&self, config: &ProviderConfig) -> Result<Arc<dyn ChatProvider>, ProviderError> {
        let anthropic_config = AnthropicConfig {
            base_url: config.base_url.clone(),
            api_key: config.api_key.expose_secret().to_owned(),
            max_tokens: config.max_tokens,
            anthropic_version: DEFAULT_ANTHROPIC_VERSION.to_owned(),
            native_web_search: config.native_web_search,
        };
        Ok(Arc::new(AnthropicMessagesProvider::new(anthropic_config)?))
    }
}
