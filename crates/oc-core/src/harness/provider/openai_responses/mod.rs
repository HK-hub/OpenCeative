//! OpenAI Responses API 协议适配器。
//!
//! 将统一 [`ChatRequest`] 映射为 `/responses` 的 `input`/`instructions`/
//! `tools` 结构，并把 Responses 事件流归一化为 [`ProviderEvent`]。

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

use request::ResponsesRequest;
use stream::ResponsesParser;

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
const RESPONSES_PATH: &str = "/responses";
const AUTHORIZATION_HEADER: &str = "Authorization";
const ACCEPT_HEADER: &str = "Accept";
const CONTENT_TYPE_HEADER: &str = "Content-Type";
const SSE_CONTENT_TYPE: &str = "text/event-stream";
const JSON_CONTENT_TYPE: &str = "application/json";
const ITEM_TYPE_FUNCTION_CALL: &str = "function_call";

/// OpenAI Responses 适配器配置。
#[derive(Clone)]
pub struct OpenAiResponsesConfig {
    base_url: String,
    api_key: String,
    native_web_search: bool,
    prompt_cache_retention: Option<String>,
}

impl fmt::Debug for OpenAiResponsesConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiResponsesConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("native_web_search", &self.native_web_search)
            .field("prompt_cache_retention", &self.prompt_cache_retention)
            .finish()
    }
}

impl OpenAiResponsesConfig {
    /// 使用默认 OpenAI 端点创建配置。
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            base_url: DEFAULT_OPENAI_BASE_URL.to_owned(),
            api_key: api_key.into(),
            native_web_search: false,
            prompt_cache_retention: None,
        }
    }

    /// 覆盖 base URL。
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// 启用 Responses 原生 Web Search。
    pub fn with_native_web_search(mut self, enabled: bool) -> Self {
        self.native_web_search = enabled;
        self
    }

    /// 设置 Prompt Cache 保留策略（例如 `24h`）。
    pub fn with_prompt_cache_retention(mut self, retention: Option<String>) -> Self {
        self.prompt_cache_retention = retention;
        self
    }

    fn validate(&self) -> Result<(), ProviderError> {
        if self.base_url.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "OpenAI Responses base_url 不能为空".to_owned(),
            ));
        }
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "OpenAI Responses api_key 不能为空".to_owned(),
            ));
        }
        Ok(())
    }

    fn endpoint(&self) -> String {
        join_url(&self.base_url, RESPONSES_PATH)
    }
}

/// OpenAI Responses Provider 适配器。
pub struct OpenAiResponsesProvider {
    transport: Arc<dyn HttpTransport>,
    config: OpenAiResponsesConfig,
    token_counter: TiktokenInputCounter,
}

impl OpenAiResponsesProvider {
    /// 使用默认 reqwest 传输创建适配器。
    pub fn new(config: OpenAiResponsesConfig) -> Result<Self, ProviderError> {
        let transport: Arc<dyn HttpTransport> = Arc::new(
            ReqwestTransport::new()
                .map_err(|error| ProviderError::Http(error.message().to_owned()))?,
        );
        Self::with_transport(config, transport)
    }

    /// 使用自定义 HTTP 传输创建适配器。
    pub fn with_transport(
        config: OpenAiResponsesConfig,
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

impl ChatProvider for OpenAiResponsesProvider {
    fn provider_name(&self) -> &str {
        "openai_responses"
    }

    fn protocol(&self) -> Option<ProviderProtocol> {
        Some(ProviderProtocol::OpenAiResponses)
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
            let wire_request = ResponsesRequest::from_chat_request(
                &request,
                self.config.native_web_search,
                self.config.prompt_cache_retention.as_deref(),
            )?;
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
                ResponsesParser::default(),
                cancel,
                initial,
            ))
        })
    }
}

/// Provider 工厂：按 [`ProviderConfig`] 创建 OpenAI Responses 适配器。
pub(crate) struct OpenAiResponsesFactory;

impl ProviderFactory for OpenAiResponsesFactory {
    fn protocol(&self) -> ProviderProtocol {
        ProviderProtocol::OpenAiResponses
    }

    fn create(&self, config: &ProviderConfig) -> Result<Arc<dyn ChatProvider>, ProviderError> {
        let responses_config = OpenAiResponsesConfig {
            base_url: config.base_url.clone(),
            api_key: config.api_key.expose_secret().to_owned(),
            native_web_search: config.native_web_search,
            prompt_cache_retention: config.prompt_cache_retention.clone(),
        };
        Ok(Arc::new(OpenAiResponsesProvider::new(responses_config)?))
    }
}
