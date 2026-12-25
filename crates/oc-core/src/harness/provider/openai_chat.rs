//! OpenAI Chat Completions 协议适配器。
//!
//! 将 [`ChatRequest`] 映射为 `/chat/completions` 请求体，并把 SSE 增量
//! 归一化为 [`ProviderEvent`]；HTTP 传输通过 [`HttpTransport`] 注入。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;

use crate::harness::execution::CancelToken;
use crate::harness::provider::sse::{SseEvent, SseParser, sse_provider_stream};
use crate::harness::provider::transport::{
    HttpTransport, ReqwestTransport, join_url, request_body, send_json,
};
use crate::harness::provider::{
    ChatMessage, ChatProvider, ChatRequest, ChatRole, ProviderConfig, ProviderError, ProviderEvent,
    ProviderFactory, ProviderFuture, ProviderProtocol, ProviderStream, ProviderToolCall,
    TokenUsage, ToolDefinition,
};

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
const OPENAI_CHAT_COMPLETIONS_PATH: &str = "/chat/completions";
const OPENAI_SSE_DONE: &str = "[DONE]";
const OPENAI_FUNCTION_TYPE: &str = "function";
const GENERATED_TOOL_CALL_ID_PREFIX: &str = "call_generated_";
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
}

impl fmt::Debug for OpenAiChatConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiChatConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

impl OpenAiChatConfig {
    /// 使用默认 OpenAI 端点创建配置。
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            base_url: DEFAULT_OPENAI_BASE_URL.to_owned(),
            api_key: api_key.into(),
        }
    }

    /// 覆盖兼容端点的 base URL。
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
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
        Ok(Self { transport, config })
    }
}

impl ChatProvider for OpenAiChatProvider {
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
            let wire_request = OpenAiChatRequest::from_chat_request(&request);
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
        };
        Ok(Arc::new(OpenAiChatProvider::new(chat_config)?))
    }
}

#[derive(Debug, serde::Serialize)]
struct OpenAiChatRequest {
    model: String,
    messages: Vec<OpenAiMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<OpenAiTool>,
    stream: bool,
}

impl OpenAiChatRequest {
    fn from_chat_request(request: &ChatRequest) -> Self {
        Self {
            model: request.model.clone(),
            messages: request
                .messages
                .iter()
                .map(OpenAiMessage::from_chat_message)
                .collect(),
            tools: request
                .tools
                .iter()
                .map(OpenAiTool::from_definition)
                .collect(),
            stream: true,
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct OpenAiMessage {
    role: ChatRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<OpenAiToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
}

impl OpenAiMessage {
    fn from_chat_message(message: &ChatMessage) -> Self {
        Self {
            role: message.role,
            content: message.content.clone(),
            tool_calls: message
                .tool_calls
                .iter()
                .map(|call| OpenAiToolCall {
                    id: call.id.clone(),
                    kind: OPENAI_FUNCTION_TYPE.to_owned(),
                    function: OpenAiFunctionCall {
                        name: call.name.clone(),
                        arguments: call.arguments.clone(),
                    },
                })
                .collect(),
            tool_call_id: message.tool_call_id.clone(),
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct OpenAiToolCall {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    function: OpenAiFunctionCall,
}

#[derive(Debug, serde::Serialize)]
struct OpenAiFunctionCall {
    name: String,
    arguments: String,
}

#[derive(Debug, serde::Serialize)]
struct OpenAiTool {
    #[serde(rename = "type")]
    kind: String,
    function: OpenAiToolDefinition,
}

impl OpenAiTool {
    fn from_definition(definition: &ToolDefinition) -> Self {
        Self {
            kind: OPENAI_FUNCTION_TYPE.to_owned(),
            function: OpenAiToolDefinition {
                name: definition.name.clone(),
                description: definition.description.clone(),
                parameters: definition.parameters.clone(),
            },
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct OpenAiToolDefinition {
    name: String,
    description: String,
    parameters: Value,
}

#[derive(Debug, Deserialize)]
struct OpenAiStreamChunk {
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
    #[serde(default)]
    usage: Option<OpenAiUsage>,
}

#[derive(Debug, Deserialize)]
struct OpenAiChoice {
    #[serde(default)]
    delta: OpenAiDelta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct OpenAiDelta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<OpenAiDeltaToolCall>>,
}

#[derive(Debug, Deserialize)]
struct OpenAiDeltaToolCall {
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<OpenAiDeltaFunction>,
}

#[derive(Debug, Default, Deserialize)]
struct OpenAiDeltaFunction {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAiUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
}

#[derive(Debug, Default)]
struct PartialToolCall {
    id: Option<String>,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
struct OpenAiChatParser {
    tool_calls: BTreeMap<usize, PartialToolCall>,
    started: BTreeSet<usize>,
    usage: TokenUsage,
    finish_reason: Option<String>,
    saw_payload: bool,
}

impl OpenAiChatParser {
    fn generated_id(index: usize) -> String {
        format!("{GENERATED_TOOL_CALL_ID_PREFIX}{index}")
    }
}

impl SseParser for OpenAiChatParser {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError> {
        if event.data.trim() == OPENAI_SSE_DONE {
            return Ok(Vec::new());
        }
        self.saw_payload = true;
        let chunk: OpenAiStreamChunk = serde_json::from_str(&event.data).map_err(|error| {
            ProviderError::Protocol(format!("OpenAI SSE 事件解析失败：{error}"))
        })?;
        let mut output = Vec::new();
        if let Some(usage) = chunk.usage {
            self.usage = TokenUsage {
                input_tokens: usage.prompt_tokens,
                output_tokens: usage.completion_tokens,
            };
            output.push(ProviderEvent::UsageReported(self.usage));
        }
        for choice in chunk.choices {
            if let Some(content) = choice.delta.content
                && !content.is_empty()
            {
                output.push(ProviderEvent::TextDelta(content));
            }
            if let Some(reasoning) = choice.delta.reasoning_content
                && !reasoning.is_empty()
            {
                output.push(ProviderEvent::ReasoningDelta(reasoning));
            }
            for call in choice.delta.tool_calls.unwrap_or_default() {
                let partial = self.tool_calls.entry(call.index).or_default();
                if let Some(id) = call.id
                    && partial.id.is_none()
                {
                    partial.id = Some(id);
                }
                let mut arguments_delta = String::new();
                if let Some(function) = call.function {
                    if let Some(name) = function.name {
                        partial.name.push_str(&name);
                    }
                    if let Some(arguments) = function.arguments {
                        partial.arguments.push_str(&arguments);
                        arguments_delta = arguments;
                    }
                }
                if self.started.insert(call.index) {
                    output.push(ProviderEvent::ToolCallStarted {
                        index: call.index,
                        id: partial
                            .id
                            .clone()
                            .unwrap_or_else(|| Self::generated_id(call.index)),
                        name: partial.name.clone(),
                    });
                }
                if !arguments_delta.is_empty() {
                    output.push(ProviderEvent::ToolCallDelta {
                        index: call.index,
                        arguments_delta,
                    });
                }
            }
            if let Some(reason) = choice.finish_reason {
                self.finish_reason = Some(reason);
            }
        }
        Ok(output)
    }

    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        if !self.saw_payload {
            return Err(ProviderError::Protocol("OpenAI 流为空".to_owned()));
        }
        let mut output = Vec::new();
        for (index, partial) in std::mem::take(&mut self.tool_calls) {
            if partial.name.trim().is_empty() {
                return Err(ProviderError::Protocol(format!(
                    "OpenAI 工具调用缺少名称（index={index}）"
                )));
            }
            let call = ProviderToolCall {
                id: partial.id.unwrap_or_else(|| Self::generated_id(index)),
                name: partial.name,
                arguments: partial.arguments,
            };
            output.push(ProviderEvent::ToolCallCompleted { index, call });
        }
        output.push(ProviderEvent::ResponseCompleted {
            finish_reason: self.finish_reason.take(),
        });
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures_util::stream;
    use serde_json::json;
    use tokio::sync::watch;

    use super::{OpenAiChatConfig, OpenAiChatParser, OpenAiChatProvider, OpenAiChatRequest};
    use crate::harness::provider::sse::{SseEvent, SseParser};
    use crate::harness::provider::transport::{
        ByteStream, HttpTransport, TransportError, TransportRequest, TransportResponse,
    };
    use crate::harness::provider::{
        ChatMessage, ChatProvider, ChatRequest, ProviderError, ProviderEvent, ProviderFuture,
        ProviderToolCall, ToolDefinition,
    };

    struct StaticTransport {
        sse: String,
        status: u16,
    }

    impl HttpTransport for StaticTransport {
        fn send(
            &self,
            _request: TransportRequest,
            _cancel: watch::Receiver<bool>,
        ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
            let chunks: Vec<Result<Vec<u8>, TransportError>> = self
                .sse
                .as_bytes()
                .chunks(12)
                .map(|chunk| Ok(chunk.to_vec()))
                .collect();
            let body: ByteStream = Box::pin(stream::iter(chunks));
            let status = self.status;
            Box::pin(async move {
                Ok(TransportResponse {
                    status,
                    headers: Default::default(),
                    body,
                })
            })
        }
    }

    #[test]
    fn openai_request_maps_messages_tools_and_tool_calls() {
        let request = ChatRequest {
            model: "test-model".to_owned(),
            messages: vec![
                ChatMessage::system("系统提示"),
                ChatMessage::user("读取文件"),
                ChatMessage::assistant(
                    None,
                    vec![ProviderToolCall {
                        id: "call_1".to_owned(),
                        name: "read_file".to_owned(),
                        arguments: r#"{"path":"a.txt"}"#.to_owned(),
                    }],
                ),
                ChatMessage::tool("call_1", "文件内容"),
            ],
            tools: vec![ToolDefinition {
                name: "read_file".to_owned(),
                description: "读取文件".to_owned(),
                parameters: json!({"type": "object"}),
            }],
        };

        let value = serde_json::to_value(OpenAiChatRequest::from_chat_request(&request))
            .expect("请求必须可序列化");
        assert_eq!(value["model"], "test-model");
        assert_eq!(value["stream"], true);
        assert_eq!(value["messages"][0]["role"], "system");
        assert_eq!(value["messages"][2]["tool_calls"][0]["type"], "function");
        assert_eq!(value["messages"][3]["tool_call_id"], "call_1");
        assert_eq!(value["tools"][0]["function"]["name"], "read_file");
    }

    #[test]
    fn openai_sse_accumulates_text_tool_calls_and_usage() {
        let mut parser = OpenAiChatParser::default();
        let frames = [
            r#"{"choices":[{"delta":{"role":"assistant","content":"你"}}]}"#,
            r#"{"choices":[{"delta":{"content":"好"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]}}]}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":5}}"#,
        ];
        let mut text = String::new();
        let mut deltas = String::new();
        let mut usage = None;
        for frame in frames {
            for event in parser
                .on_event(SseEvent {
                    event: None,
                    data: frame.to_owned(),
                })
                .expect("OpenAI 事件必须可解析")
            {
                match event {
                    ProviderEvent::TextDelta(delta) => text.push_str(&delta),
                    ProviderEvent::ToolCallDelta {
                        arguments_delta, ..
                    } => {
                        deltas.push_str(&arguments_delta);
                    }
                    ProviderEvent::UsageReported(reported) => usage = Some(reported),
                    _ => {}
                }
            }
        }
        let events = parser.finish().expect("流结束");
        let completed = events
            .iter()
            .find_map(|event| match event {
                ProviderEvent::ToolCallCompleted { call, .. } => Some(call.clone()),
                _ => None,
            })
            .expect("工具调用完成事件");
        assert_eq!(text, "你好");
        assert_eq!(deltas, r#"{"path":"a.txt"}"#);
        assert_eq!(completed.id, "call_1");
        assert_eq!(completed.name, "read_file");
        assert_eq!(completed.arguments, r#"{"path":"a.txt"}"#);
        let usage = usage.expect("用量事件");
        assert_eq!(usage.input_tokens, 10);
        assert_eq!(usage.output_tokens, 5);
    }

    #[tokio::test]
    async fn openai_provider_streams_and_collects_over_injected_transport() {
        let sse = [
            r#"data: {"choices":[{"delta":{"content":"完成"}}]}"#,
            "",
            r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
            "",
            "data: [DONE]",
            "",
        ]
        .join("\n");
        let transport = Arc::new(StaticTransport { sse, status: 200 });
        let provider = OpenAiChatProvider::with_transport(
            OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
            transport,
        )
        .expect("创建适配器");
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let response = provider
            .complete(
                ChatRequest {
                    model: "gpt-4o-mini".to_owned(),
                    messages: vec![ChatMessage::user("hi")],
                    tools: Vec::new(),
                },
                cancel_rx,
            )
            .await
            .expect("响应应成功聚合");
        assert_eq!(response.content.as_deref(), Some("完成"));
    }

    #[tokio::test]
    async fn openai_provider_maps_http_status_to_classified_errors() {
        let transport = Arc::new(StaticTransport {
            sse: r#"{"error":{"message":"slow down"}}"#.to_owned(),
            status: 429,
        });
        let provider = OpenAiChatProvider::with_transport(
            OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
            transport,
        )
        .expect("创建适配器");
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let error = provider
            .stream(
                ChatRequest {
                    model: "gpt-4o-mini".to_owned(),
                    messages: Vec::new(),
                    tools: Vec::new(),
                },
                cancel_rx,
            )
            .await
            .err()
            .expect("429 必须失败");
        assert!(matches!(error, ProviderError::RateLimited { .. }));
    }
}
