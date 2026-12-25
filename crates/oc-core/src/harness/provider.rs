//! Provider 端口、确定性 Mock 与 OpenAI Chat 流式适配器。
//!
//! 领域层只依赖 [`ChatProvider`] trait 与协议无关的请求/响应类型；
//! 具体 wire protocol 转换与 SSE 解析封装在适配器内部，避免厂商类型泄漏。

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use futures_util::StreamExt;
use reqwest::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;

/// Provider 异步调用返回的 boxed future。
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
const OPENAI_CHAT_COMPLETIONS_PATH: &str = "/chat/completions";
const OPENAI_STREAM_DATA_PREFIX: &str = "data:";
const OPENAI_SSE_DONE: &str = "[DONE]";
const OPENAI_FUNCTION_TYPE: &str = "function";
const GENERATED_TOOL_CALL_ID_PREFIX: &str = "call_generated_";
const PROVIDER_ERROR_BODY_LIMIT: usize = 2_048;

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

/// 一次同步完成的模型请求。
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

/// 模型一次完整响应；流式增量已在适配器内部合并。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChatResponse {
    /// 助手文本内容。
    pub content: Option<String>,
    /// 工具调用列表；非空时本轮应进入工具执行。
    pub tool_calls: Vec<ProviderToolCall>,
    /// 模型报告的用量。
    pub usage: TokenUsage,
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
    /// 协议解析失败或响应缺少必要字段。
    #[error("Provider 协议错误：{0}")]
    Protocol(String),
}

/// 领域层依赖的模型 Provider 端口。
pub trait ChatProvider: Send + Sync {
    /// 执行一次完整对话请求，并在适配器内部合并流式增量。
    fn complete(
        &self,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
    ) -> ProviderFuture<'_, Result<ChatResponse, ProviderError>>;

    /// 返回 Provider 是否具备可用配置。
    fn is_configured(&self) -> bool {
        true
    }
}

/// 尚未配置任何模型凭据时的占位 Provider。
#[derive(Debug, Default)]
pub struct UnconfiguredProvider;

impl ChatProvider for UnconfiguredProvider {
    fn complete(
        &self,
        _request: ChatRequest,
        _cancel: watch::Receiver<bool>,
    ) -> ProviderFuture<'_, Result<ChatResponse, ProviderError>> {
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
    fn complete(
        &self,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
    ) -> ProviderFuture<'_, Result<ChatResponse, ProviderError>> {
        Box::pin(async move {
            self.lock_requests().push(request);
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            self.lock_responses()
                .pop_front()
                .ok_or_else(|| ProviderError::Protocol("MockProvider 响应已耗尽".to_owned()))
        })
    }
}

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
            return Err(ProviderError::Protocol(
                "OpenAI base_url 不能为空".to_owned(),
            ));
        }
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::Protocol(
                "OpenAI api_key 不能为空".to_owned(),
            ));
        }
        Ok(())
    }
}

/// 通过 SSE 流式接收并合并 OpenAI Chat Completions 的 Provider 适配器。
pub struct OpenAiChatProvider {
    client: reqwest::Client,
    config: OpenAiChatConfig,
}

impl OpenAiChatProvider {
    /// 创建 OpenAI Chat 适配器；构造时校验凭据与端点配置。
    pub fn new(config: OpenAiChatConfig) -> Result<Self, ProviderError> {
        config.validate()?;
        let client = reqwest::Client::builder()
            .build()
            .map_err(|error| ProviderError::Http(error.to_string()))?;
        Ok(Self { client, config })
    }

    fn endpoint(&self) -> String {
        format!(
            "{}{}",
            self.config.base_url.trim_end_matches('/'),
            OPENAI_CHAT_COMPLETIONS_PATH
        )
    }
}

impl ChatProvider for OpenAiChatProvider {
    fn complete(
        &self,
        request: ChatRequest,
        mut cancel: watch::Receiver<bool>,
    ) -> ProviderFuture<'_, Result<ChatResponse, ProviderError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            if request.model.trim().is_empty() {
                return Err(ProviderError::Protocol("模型标识不能为空".to_owned()));
            }

            let endpoint = self.endpoint();
            let wire_request = OpenAiChatRequest::from_chat_request(&request);
            let send = async {
                let response = self
                    .client
                    .post(endpoint)
                    .bearer_auth(&self.config.api_key)
                    .json(&wire_request)
                    .send()
                    .await
                    .map_err(|error| ProviderError::Http(error.to_string()))?;
                let status = response.status();
                if !status.is_success() {
                    let body = response.text().await.unwrap_or_default();
                    let message: String = body.chars().take(PROVIDER_ERROR_BODY_LIMIT).collect();
                    return Err(ProviderError::HttpStatus {
                        status: status.as_u16(),
                        message,
                    });
                }
                stream_openai_response(response).await
            };

            tokio::select! {
                result = send => result,
                _ = cancel.changed() => Err(ProviderError::Cancelled),
            }
        })
    }
}

#[derive(Debug, Serialize)]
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

#[derive(Debug, Serialize)]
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

#[derive(Debug, Serialize)]
struct OpenAiToolCall {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    function: OpenAiFunctionCall,
}

#[derive(Debug, Serialize)]
struct OpenAiFunctionCall {
    name: String,
    arguments: String,
}

#[derive(Debug, Serialize)]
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

#[derive(Debug, Serialize)]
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
    delta: OpenAiDelta,
}

#[derive(Debug, Default, Deserialize)]
struct OpenAiDelta {
    #[serde(default)]
    content: Option<String>,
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
struct OpenAiSseAccumulator {
    data_lines: Vec<String>,
    content: String,
    tool_calls: BTreeMap<usize, PartialToolCall>,
    usage: TokenUsage,
    done: bool,
}

impl OpenAiSseAccumulator {
    fn is_done(&self) -> bool {
        self.done
    }

    fn feed_line(&mut self, raw_line: &str) -> Result<(), ProviderError> {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            return self.flush_event();
        }
        if line.starts_with(':') {
            return Ok(());
        }
        if let Some(data) = line.strip_prefix(OPENAI_STREAM_DATA_PREFIX) {
            self.data_lines.push(data.trim_start().to_owned());
        }
        Ok(())
    }

    fn flush_event(&mut self) -> Result<(), ProviderError> {
        if self.data_lines.is_empty() {
            return Ok(());
        }
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        if data.trim() == OPENAI_SSE_DONE {
            self.done = true;
            return Ok(());
        }

        let chunk: OpenAiStreamChunk = serde_json::from_str(&data).map_err(|error| {
            ProviderError::Protocol(format!("OpenAI SSE 事件解析失败：{error}"))
        })?;
        if let Some(usage) = chunk.usage {
            self.usage = TokenUsage {
                input_tokens: usage.prompt_tokens,
                output_tokens: usage.completion_tokens,
            };
        }
        for choice in chunk.choices {
            if let Some(content) = choice.delta.content {
                self.content.push_str(&content);
            }
            for call in choice.delta.tool_calls.unwrap_or_default() {
                let partial = self.tool_calls.entry(call.index).or_default();
                if let Some(id) = call.id {
                    partial.id = Some(id);
                }
                if let Some(function) = call.function {
                    if let Some(name) = function.name {
                        partial.name.push_str(&name);
                    }
                    if let Some(arguments) = function.arguments {
                        partial.arguments.push_str(&arguments);
                    }
                }
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<ChatResponse, ProviderError> {
        self.flush_event()?;
        let mut tool_calls = Vec::with_capacity(self.tool_calls.len());
        for (index, partial) in self.tool_calls {
            if partial.name.trim().is_empty() {
                return Err(ProviderError::Protocol(format!(
                    "OpenAI 工具调用缺少名称（index={index}）"
                )));
            }
            tool_calls.push(ProviderToolCall {
                id: partial
                    .id
                    .unwrap_or_else(|| format!("{GENERATED_TOOL_CALL_ID_PREFIX}{index}")),
                name: partial.name,
                arguments: partial.arguments,
            });
        }
        let content = if self.content.is_empty() {
            None
        } else {
            Some(self.content)
        };
        Ok(ChatResponse {
            content,
            tool_calls,
            usage: self.usage,
        })
    }
}

async fn stream_openai_response(response: Response) -> Result<ChatResponse, ProviderError> {
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut accumulator = OpenAiSseAccumulator::default();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| ProviderError::Http(error.to_string()))?;
        buffer.extend_from_slice(&chunk);
        while let Some(newline) = buffer.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = buffer.drain(..=newline).collect();
            line.pop();
            let line = std::str::from_utf8(&line)
                .map_err(|error| ProviderError::Protocol(format!("SSE 行不是 UTF-8：{error}")))?;
            accumulator.feed_line(line)?;
            if accumulator.is_done() {
                return accumulator.finish();
            }
        }
    }

    if !buffer.is_empty() {
        let line = std::str::from_utf8(&buffer)
            .map_err(|error| ProviderError::Protocol(format!("SSE 行不是 UTF-8：{error}")))?;
        accumulator.feed_line(line)?;
    }
    accumulator.finish()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        ChatMessage, ChatProvider, ChatRequest, ChatResponse, MockProvider, OpenAiChatRequest,
        OpenAiSseAccumulator, ProviderToolCall, ToolDefinition,
    };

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
        let mut accumulator = OpenAiSseAccumulator::default();
        for line in [
            r#"data: {"choices":[{"delta":{"role":"assistant","content":"你"}}]}"#,
            "",
            r#"data: {"choices":[{"delta":{"content":"好"}}]}"#,
            "",
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]}"#,
            "",
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]}}]}"#,
            "",
            r#"data: {"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":5}}"#,
            "",
            "data: [DONE]",
            "",
        ] {
            accumulator.feed_line(line).expect("SSE 行必须可解析");
        }

        let response = accumulator.finish().expect("SSE 完成");
        assert_eq!(response.content.as_deref(), Some("你好"));
        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(response.tool_calls[0].id, "call_1");
        assert_eq!(response.tool_calls[0].name, "read_file");
        assert_eq!(response.tool_calls[0].arguments, r#"{"path":"a.txt"}"#);
        assert_eq!(response.usage.input_tokens, 10);
        assert_eq!(response.usage.output_tokens, 5);
    }

    #[tokio::test]
    async fn mock_provider_returns_scripted_responses_and_records_requests() {
        let provider = MockProvider::new(vec![ChatResponse {
            content: Some("完成".to_owned()),
            tool_calls: Vec::new(),
            usage: Default::default(),
        }]);
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let request = ChatRequest {
            model: "mock".to_owned(),
            messages: vec![ChatMessage::user("你好")],
            tools: Vec::new(),
        };
        let response = provider
            .complete(request.clone(), cancel_rx)
            .await
            .expect("MockProvider 返回脚本响应");
        assert_eq!(response.content.as_deref(), Some("完成"));
        assert_eq!(provider.recorded_requests(), vec![request]);
    }
}
