//! OpenAI Chat Completions 协议适配器。
//!
//! 将 [`ChatRequest`] 映射为 `/chat/completions` 请求体，并把 SSE 增量
//! 归一化为 [`ProviderEvent`]；HTTP 传输通过 [`HttpTransport`] 注入。

mod request;
mod stream;

use std::fmt;
use std::sync::Arc;

use crate::harness::credentials::ExposeSecret;
use crate::harness::execution::CancelToken;
use crate::harness::provider::sse::sse_provider_stream;
use crate::harness::provider::token_count::TiktokenInputCounter;
use crate::harness::provider::transport::{
    HttpTransport, ReqwestTransport, join_url, request_body, send_json,
};
use crate::harness::provider::{
    ChatProvider, ChatRequest, ProviderConfig, ProviderError, ProviderEvent, ProviderFactory,
    ProviderFuture, ProviderProtocol, ProviderStream, TokenCount,
};

use request::OpenAiChatRequest;
use stream::OpenAiChatParser;

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
const OPENAI_CHAT_COMPLETIONS_PATH: &str = "/chat/completions";
const AUTHORIZATION_HEADER: &str = "Authorization";
const ACCEPT_HEADER: &str = "Accept";
const CONTENT_TYPE_HEADER: &str = "Content-Type";
const SSE_CONTENT_TYPE: &str = "text/event-stream";
const JSON_CONTENT_TYPE: &str = "application/json";

/// OpenAI Chat Completions 适配器配置。
#[derive(Clone)]
pub struct OpenAiChatConfig {
    base_url: String,
    api_key: String,
    native_web_search: bool,
}

impl fmt::Debug for OpenAiChatConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiChatConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("native_web_search", &self.native_web_search)
            .finish()
    }
}

impl OpenAiChatConfig {
    /// 使用默认 OpenAI 端点创建配置。
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            base_url: DEFAULT_OPENAI_BASE_URL.to_owned(),
            api_key: api_key.into(),
            native_web_search: false,
        }
    }

    /// 覆盖兼容端点的 base URL。
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// 启用 Provider 原生 Web Search。
    pub fn with_native_web_search(mut self, enabled: bool) -> Self {
        self.native_web_search = enabled;
        self
    }

    fn validate(&self) -> Result<(), ProviderError> {
        if self.base_url.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "OpenAI base_url 不能为空".to_owned(),
            ));
        }
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "OpenAI api_key 不能为空".to_owned(),
            ));
        }
        Ok(())
    }

    fn endpoint(&self) -> String {
        join_url(&self.base_url, OPENAI_CHAT_COMPLETIONS_PATH)
    }
}

/// OpenAI Chat Completions Provider 适配器。
pub struct OpenAiChatProvider {
    transport: Arc<dyn HttpTransport>,
    config: OpenAiChatConfig,
    token_counter: TiktokenInputCounter,
}

impl OpenAiChatProvider {
    /// 使用默认 reqwest 传输创建适配器。
    pub fn new(config: OpenAiChatConfig) -> Result<Self, ProviderError> {
        let transport: Arc<dyn HttpTransport> = Arc::new(
            ReqwestTransport::new()
                .map_err(|error| ProviderError::Http(error.message().to_owned()))?,
        );
        Self::with_transport(config, transport)
    }

    /// 使用自定义 HTTP 传输创建适配器（测试/回放）。
    pub fn with_transport(
        config: OpenAiChatConfig,
        transport: Arc<dyn HttpTransport>,
    ) -> Result<Self, ProviderError> {
        config.validate()?;
        Ok(Self {
            transport,
            config,
            token_counter: TiktokenInputCounter::default(),
        })
    }
}

impl ChatProvider for OpenAiChatProvider {
    fn provider_name(&self) -> &str {
        "openai_chat"
    }

    fn protocol(&self) -> Option<ProviderProtocol> {
        Some(ProviderProtocol::OpenAiChat)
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
            Ok(self.token_counter.count_for_model(&request))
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
            let wire_request =
                OpenAiChatRequest::from_chat_request(&request, self.config.native_web_search)?;
            let body = request_body(&wire_request)?;
            let headers = vec![
                (
                    AUTHORIZATION_HEADER.to_owned(),
                    format!("Bearer {}", self.config.api_key),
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
                OpenAiChatParser::default(),
                cancel,
                initial,
            ))
        })
    }
}

/// Provider 工厂：按 [`ProviderConfig`] 创建 OpenAI Chat 适配器。
pub(crate) struct OpenAiChatFactory;

impl ProviderFactory for OpenAiChatFactory {
    fn protocol(&self) -> ProviderProtocol {
        ProviderProtocol::OpenAiChat
    }

    fn create(&self, config: &ProviderConfig) -> Result<Arc<dyn ChatProvider>, ProviderError> {
        let chat_config = OpenAiChatConfig {
            base_url: config.base_url.clone(),
            api_key: config.api_key.expose_secret().to_owned(),
            native_web_search: config.native_web_search,
        };
        Ok(Arc::new(OpenAiChatProvider::new(chat_config)?))
    }
}
