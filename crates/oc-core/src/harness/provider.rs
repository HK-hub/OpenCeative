//! Provider 端口、统一事件流、模型目录与多协议适配器。
//!
//! 领域层只依赖 [`ChatProvider`]、[`ProviderEvent`] 与协议无关的请求/响应
//! 类型；wire protocol、HTTP 传输、SSE 解析与重试策略都在适配器层。
//! 首批协议：`openai_chat`、`openai_responses`、`anthropic_messages`。

mod anthropic;
mod catalog;
mod openai_chat;
mod openai_responses;
mod retry;
pub(crate) mod sse;
mod transport;

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::harness::credentials::SecretString;
use crate::harness::execution::CancelToken;

pub use anthropic::{AnthropicConfig, AnthropicMessagesProvider};
pub use catalog::{
    CatalogError, ModelCapabilities, ModelCatalog, ModelDescriptor, StaticModelCatalog,
    default_capabilities,
};
pub use openai_chat::{OpenAiChatConfig, OpenAiChatProvider};
pub use openai_responses::{OpenAiResponsesConfig, OpenAiResponsesProvider};
pub use retry::{ExponentialBackoffRetry, RetryPolicy, RetryingProvider};
pub use transport::{
    ByteStream, HttpTransport, ReqwestTransport, TransportError, TransportRequest,
    TransportResponse,
};

/// Provider 异步调用返回的 boxed future。
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 统一 Provider 事件流；流内错误与事件共用同一通道，避免伪造完成。
pub type ProviderStream = Pin<Box<dyn Stream<Item = Result<ProviderEvent, ProviderError>> + Send>>;

/// 协议适配器默认最大输出 token 数。
pub const DEFAULT_PROVIDER_MAX_TOKENS: u64 = 4_096;

/// 与 Provider 协议解耦的消息角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    /// 系统提示。
    System,
    /// 用户输入。
    User,
    /// 助手消息。
    Assistant,
    /// 工具结果。
    Tool,
}

/// Provider 返回的工具调用声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderToolCall {
    /// Provider 分配的调用标识。
    pub id: String,
    /// 工具名称。
    pub name: String,
    /// 原始 JSON 参数文本。
    pub arguments: String,
}

/// 发送给 Provider 的规范化聊天消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// 消息角色。
    pub role: ChatRole,
    /// 文本内容；仅工具调用消息时可为 `None`。
    pub content: Option<String>,
    /// 助手消息携带的工具调用。
    pub tool_calls: Vec<ProviderToolCall>,
    /// 工具结果消息关联的调用标识。
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    /// 创建系统消息。
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// 创建用户消息。
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// 创建助手消息。
    pub fn assistant(content: Option<String>, tool_calls: Vec<ProviderToolCall>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content,
            tool_calls,
            tool_call_id: None,
        }
    }

    /// 创建工具结果消息。
    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Tool,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
        }
    }
}

/// 暴露给模型的工具声明。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    /// 工具名称。
    pub name: String,
    /// 工具用途描述。
    pub description: String,
    /// JSON Schema 参数定义。
    pub parameters: Value,
}

/// 一次模型请求。
#[derive(Debug, Clone, PartialEq)]
pub struct ChatRequest {
    /// 模型标识。
    pub model: String,
    /// 按时间顺序排列的消息历史。
    pub messages: Vec<ChatMessage>,
    /// 可用工具声明。
    pub tools: Vec<ToolDefinition>,
}

/// 统一后的 token 用量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    /// 输入 token 数。
    pub input_tokens: u64,
    /// 输出 token 数。
    pub output_tokens: u64,
}

/// 模型一次完整响应；由统一事件流聚合而来。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChatResponse {
    /// 助手文本内容。
    pub content: Option<String>,
    /// 工具调用列表；非空时本轮应进入工具执行。
    pub tool_calls: Vec<ProviderToolCall>,
    /// 模型报告的用量。
    pub usage: TokenUsage,
}

/// 统一 Provider 事件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderEvent {
    /// 响应开始，携带实际使用的模型。
    ResponseStarted {
        /// 模型标识。
        model: String,
    },
    /// 文本增量。
    TextDelta(String),
    /// 推理/思考增量。
    ReasoningDelta(String),
    /// 工具调用开始。
    ToolCallStarted {
        /// 工具调用序号。
        index: usize,
        /// Provider 调用标识。
        id: String,
        /// 工具名称。
        name: String,
    },
    /// 工具参数增量。
    ToolCallDelta {
        /// 工具调用序号。
        index: usize,
        /// 参数 JSON 片段。
        arguments_delta: String,
    },
    /// 工具调用完成，参数已拼接完整。
    ToolCallCompleted {
        /// 工具调用序号。
        index: usize,
        /// 完整调用内容。
        call: ProviderToolCall,
    },
    /// 用量报告。
    UsageReported(TokenUsage),
    /// 响应完成。
    ResponseCompleted {
        /// 协议原始终止原因。
        finish_reason: Option<String>,
    },
}

/// Provider 错误分类；供重试策略、UI 与指标统一消费。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderErrorKind {
    /// Core 尚未配置 Provider。
    NotConfigured,
    /// 请求被取消信号中止。
    Cancelled,
    /// 认证或权限失败。
    Auth,
    /// 请求参数或协议内容非法。
    InvalidRequest,
    /// 限流或配额不足。
    RateLimited,
    /// 可重试的瞬态错误（网络、5xx）。
    Transient,
    /// 上下文超限，应交给上层压缩或显式失败。
    ContextOverflow,
    /// 协议解析失败或响应缺少必要字段。
    Protocol,
}

/// Provider 调用错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// Core 尚未配置 Provider。
    #[error("尚未配置可用的模型 Provider")]
    NotConfigured,
    /// 请求被取消信号中止。
    #[error("Provider 请求已取消")]
    Cancelled,
    /// HTTP 传输失败。
    #[error("Provider HTTP 请求失败：{0}")]
    Http(String),
    /// Provider 返回非成功 HTTP 状态。
    #[error("Provider 返回错误状态 {status}：{message}")]
    HttpStatus {
        /// HTTP 状态码。
        status: u16,
        /// 截断后的响应体诊断信息。
        message: String,
    },
    /// Provider 触发限流；携带可选的重试等待时间。
    #[error("Provider 触发限流，建议等待 {retry_after_ms:?}ms")]
    RateLimited {
        /// `Retry-After` 解析出的等待毫秒数。
        retry_after_ms: Option<u64>,
    },
    /// 认证失败。
    #[error("Provider 认证失败：{0}")]
    Auth(String),
    /// 请求无效。
    #[error("Provider 请求无效：{0}")]
    InvalidRequest(String),
    /// 上下文超限。
    #[error("模型上下文超限：{0}")]
    ContextOverflow(String),
    /// 协议解析失败或响应缺少必要字段。
    #[error("Provider 协议错误：{0}")]
    Protocol(String),
    /// 协议不受支持。
    #[error("不支持的 Provider 协议：{0}")]
    UnsupportedProtocol(String),
}

impl ProviderError {
    /// 返回稳定错误分类。
    pub fn kind(&self) -> ProviderErrorKind {
        match self {
            Self::NotConfigured => ProviderErrorKind::NotConfigured,
            Self::Cancelled => ProviderErrorKind::Cancelled,
            Self::Http(_) => ProviderErrorKind::Transient,
            Self::HttpStatus { status, .. } if (500..600).contains(status) => {
                ProviderErrorKind::Transient
            }
            Self::HttpStatus { status, .. } if *status == 401 || *status == 403 => {
                ProviderErrorKind::Auth
            }
            Self::HttpStatus { .. } => ProviderErrorKind::InvalidRequest,
            Self::RateLimited { .. } => ProviderErrorKind::RateLimited,
            Self::Auth(_) => ProviderErrorKind::Auth,
            Self::InvalidRequest(_) => ProviderErrorKind::InvalidRequest,
            Self::ContextOverflow(_) => ProviderErrorKind::ContextOverflow,
            Self::Protocol(_) | Self::UnsupportedProtocol(_) => ProviderErrorKind::Protocol,
        }
    }

    /// 是否允许自动重试；副作用工具与认证/参数错误不重试。
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind(),
            ProviderErrorKind::RateLimited | ProviderErrorKind::Transient
        )
    }

    /// 限流错误携带的建议等待时间。
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::RateLimited { retry_after_ms } => *retry_after_ms,
            _ => None,
        }
    }

    /// 供 span 状态与失败码使用的稳定分类名。
    pub fn failure_kind_name(&self) -> &'static str {
        match self.kind() {
            ProviderErrorKind::NotConfigured => "not_configured",
            ProviderErrorKind::Cancelled => "cancelled",
            ProviderErrorKind::Auth => "auth",
            ProviderErrorKind::InvalidRequest => "invalid_request",
            ProviderErrorKind::RateLimited => "rate_limited",
            ProviderErrorKind::Transient => "transient",
            ProviderErrorKind::ContextOverflow => "context_overflow",
            ProviderErrorKind::Protocol => "protocol",
        }
    }
}

/// 领域层依赖的模型 Provider 端口。
pub trait ChatProvider: Send + Sync {
    /// 返回指定模型的能力声明。
    fn capabilities(&self, model: &str) -> ModelCapabilities {
        default_capabilities(model)
    }

    /// 发起流式请求并返回统一事件流。
    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>>;

    /// 消费完整事件流并返回聚合响应。
    fn complete(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ChatResponse, ProviderError>> {
        Box::pin(async move {
            let stream = self.stream(request, cancel).await?;
            collect_response(stream).await
        })
    }

    /// 返回 Provider 是否具备可用配置。
    fn is_configured(&self) -> bool {
        true
    }
}

/// 将统一事件流聚合为完整响应。
pub async fn collect_response(mut stream: ProviderStream) -> Result<ChatResponse, ProviderError> {
    use futures_util::StreamExt;

    let mut response = ChatResponse::default();
    while let Some(event) = stream.next().await {
        match event? {
            ProviderEvent::TextDelta(delta) => {
                response
                    .content
                    .get_or_insert_with(String::new)
                    .push_str(&delta);
            }
            ProviderEvent::ToolCallCompleted { call, .. } => response.tool_calls.push(call),
            ProviderEvent::UsageReported(usage) => response.usage = usage,
            ProviderEvent::ResponseStarted { .. }
            | ProviderEvent::ReasoningDelta(_)
            | ProviderEvent::ToolCallStarted { .. }
            | ProviderEvent::ToolCallDelta { .. }
            | ProviderEvent::ResponseCompleted { .. } => {}
        }
    }
    Ok(response)
}

/// Provider 协议标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderProtocol {
    /// OpenAI Chat Completions。
    OpenAiChat,
    /// OpenAI Responses API。
    OpenAiResponses,
    /// Anthropic Messages API。
    AnthropicMessages,
}

impl ProviderProtocol {
    /// 转为配置值字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiChat => "openai_chat",
            Self::OpenAiResponses => "openai_responses",
            Self::AnthropicMessages => "anthropic_messages",
        }
    }

    /// 从配置值解析协议。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai_chat" => Some(Self::OpenAiChat),
            "openai_responses" => Some(Self::OpenAiResponses),
            "anthropic_messages" => Some(Self::AnthropicMessages),
            _ => None,
        }
    }
}

/// Provider 实例化配置；`Debug` 对密钥脱敏。
#[derive(Clone)]
pub struct ProviderConfig {
    /// 协议类型。
    pub protocol: ProviderProtocol,
    /// 端点 base URL。
    pub base_url: String,
    /// API Key 秘密值。
    pub api_key: SecretString,
    /// 请求的最大输出 token 数。
    pub max_tokens: u64,
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderConfig")
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("max_tokens", &self.max_tokens)
            .finish()
    }
}

impl ProviderConfig {
    /// 创建默认最大输出配置。
    pub fn new(
        protocol: ProviderProtocol,
        base_url: impl Into<String>,
        api_key: SecretString,
    ) -> Self {
        Self {
            protocol,
            base_url: base_url.into(),
            api_key,
            max_tokens: DEFAULT_PROVIDER_MAX_TOKENS,
        }
    }

    /// 覆盖最大输出 token 数。
    pub fn with_max_tokens(mut self, max_tokens: u64) -> Self {
        self.max_tokens = max_tokens;
        self
    }
}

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
        registry.register(Arc::new(openai_chat::OpenAiChatFactory));
        registry.register(Arc::new(openai_responses::OpenAiResponsesFactory));
        registry.register(Arc::new(anthropic::AnthropicMessagesFactory));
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

/// 用于确定性测试与录制的脚本化 Provider。
#[derive(Debug, Default)]
pub struct MockProvider {
    responses: Mutex<VecDeque<ChatResponse>>,
    requests: Mutex<Vec<ChatRequest>>,
}

impl MockProvider {
    /// 使用预置响应队列创建 Mock Provider。
    pub fn new(responses: Vec<ChatResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// 追加一条脚本化响应。
    pub fn push_response(&self, response: ChatResponse) {
        self.lock_responses().push_back(response);
    }

    /// 返回已记录的全部请求快照。
    pub fn recorded_requests(&self) -> Vec<ChatRequest> {
        self.lock_requests().clone()
    }

    fn lock_responses(&self) -> std::sync::MutexGuard<'_, VecDeque<ChatResponse>> {
        self.responses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_requests(&self) -> std::sync::MutexGuard<'_, Vec<ChatRequest>> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl ChatProvider for MockProvider {
    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            self.lock_requests().push(request.clone());
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            let response = self
                .lock_responses()
                .pop_front()
                .ok_or_else(|| ProviderError::Protocol("MockProvider 响应已耗尽".to_owned()))?;
            let mut events: Vec<Result<ProviderEvent, ProviderError>> = Vec::new();
            events.push(Ok(ProviderEvent::ResponseStarted {
                model: request.model,
            }));
            if let Some(content) = response.content {
                events.push(Ok(ProviderEvent::TextDelta(content)));
            }
            for (index, call) in response.tool_calls.into_iter().enumerate() {
                events.push(Ok(ProviderEvent::ToolCallStarted {
                    index,
                    id: call.id.clone(),
                    name: call.name.clone(),
                }));
                events.push(Ok(ProviderEvent::ToolCallDelta {
                    index,
                    arguments_delta: call.arguments.clone(),
                }));
                events.push(Ok(ProviderEvent::ToolCallCompleted { index, call }));
            }
            events.push(Ok(ProviderEvent::UsageReported(response.usage)));
            events.push(Ok(ProviderEvent::ResponseCompleted {
                finish_reason: None,
            }));
            let stream: ProviderStream = Box::pin(futures_util::stream::iter(events));
            Ok(stream)
        })
    }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;

    use super::{
        ChatMessage, ChatProvider, ChatRequest, ChatResponse, MockProvider, ProviderEvent,
        ProviderToolCall,
    };

    #[tokio::test]
    async fn mock_provider_streams_normalized_events_and_records_requests() {
        let scripted = ChatResponse {
            content: Some("完成".to_owned()),
            tool_calls: vec![ProviderToolCall {
                id: "call_1".to_owned(),
                name: "read_file".to_owned(),
                arguments: r#"{"path":"a.txt"}"#.to_owned(),
            }],
            usage: Default::default(),
        };
        let provider = MockProvider::new(vec![scripted.clone(), scripted]);
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let request = ChatRequest {
            model: "mock".to_owned(),
            messages: vec![ChatMessage::user("你好")],
            tools: Vec::new(),
        };
        let mut stream = provider
            .stream(request.clone(), cancel_rx.clone())
            .await
            .expect("MockProvider 返回事件流");
        let first = stream.next().await.expect("流非空").expect("首个事件成功");
        assert!(matches!(first, ProviderEvent::ResponseStarted { .. }));

        let response = provider
            .complete(request.clone(), cancel_rx)
            .await
            .expect("MockProvider 通过默认 complete 聚合响应");
        assert_eq!(response.content.as_deref(), Some("完成"));
        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(provider.recorded_requests()[0], request);
    }
}
