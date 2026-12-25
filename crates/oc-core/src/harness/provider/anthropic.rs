//! Anthropic Messages API 协议适配器。
//!
//! 将统一 [`ChatRequest`] 映射为 `/v1/messages` 的 `system`/`messages`/
//! `tools` 结构，并把 Anthropic SSE 事件归一化为 [`ProviderEvent`]。

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::harness::execution::CancelToken;
use crate::harness::provider::sse::{SseEvent, SseParser, sse_provider_stream};
use crate::harness::provider::transport::{
    HttpTransport, ReqwestTransport, join_url, request_body, send_json,
};
use crate::harness::provider::{
    ChatProvider, ChatRequest, ChatRole, DEFAULT_PROVIDER_MAX_TOKENS, ProviderConfig,
    ProviderError, ProviderEvent, ProviderFactory, ProviderFuture, ProviderProtocol,
    ProviderStream, ProviderToolCall, TokenUsage,
};

const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
const MESSAGES_PATH: &str = "/v1/messages";
const DEFAULT_ANTHROPIC_VERSION: &str = "2023-06-01";
const API_KEY_HEADER: &str = "x-api-key";
const ANTHROPIC_VERSION_HEADER: &str = "anthropic-version";
const CONTENT_TYPE_HEADER: &str = "Content-Type";
const ACCEPT_HEADER: &str = "Accept";
const SSE_CONTENT_TYPE: &str = "text/event-stream";
const JSON_CONTENT_TYPE: &str = "application/json";
const ROLE_USER: &str = "user";
const ROLE_ASSISTANT: &str = "assistant";
const BLOCK_TYPE_TEXT: &str = "text";
const BLOCK_TYPE_TOOL_USE: &str = "tool_use";
const BLOCK_TYPE_TOOL_RESULT: &str = "tool_result";

/// Anthropic Messages 适配器配置。
#[derive(Clone)]
pub struct AnthropicConfig {
    base_url: String,
    api_key: String,
    max_tokens: u64,
    anthropic_version: String,
}

impl fmt::Debug for AnthropicConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AnthropicConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("max_tokens", &self.max_tokens)
            .field("anthropic_version", &self.anthropic_version)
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
                AnthropicRequest::from_chat_request(&request, self.config.max_tokens)?;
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
        };
        Ok(Arc::new(AnthropicMessagesProvider::new(anthropic_config)?))
    }
}

#[derive(Debug, serde::Serialize)]
struct AnthropicRequest {
    model: String,
    max_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    messages: Vec<AnthropicMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<AnthropicTool>,
    stream: bool,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicMessage {
    role: &'static str,
    content: Vec<Value>,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicTool {
    name: String,
    description: String,
    input_schema: Value,
}

impl AnthropicRequest {
    fn from_chat_request(request: &ChatRequest, max_tokens: u64) -> Result<Self, ProviderError> {
        let mut system_parts = Vec::new();
        let mut messages: Vec<AnthropicMessage> = Vec::new();
        for message in &request.messages {
            match message.role {
                ChatRole::System => {
                    if let Some(content) = &message.content {
                        system_parts.push(content.clone());
                    }
                }
                ChatRole::User => push_block(
                    &mut messages,
                    ROLE_USER,
                    json!({"type": BLOCK_TYPE_TEXT, "text": message.content.clone().unwrap_or_default()}),
                ),
                ChatRole::Assistant => {
                    let mut blocks = Vec::new();
                    if let Some(content) = &message.content
                        && !content.is_empty()
                    {
                        blocks.push(json!({"type": BLOCK_TYPE_TEXT, "text": content}));
                    }
                    for call in &message.tool_calls {
                        let input: Value =
                            serde_json::from_str(&call.arguments).map_err(|error| {
                                ProviderError::Protocol(format!(
                                    "Anthropic 工具参数不是合法 JSON：{error}"
                                ))
                            })?;
                        blocks.push(json!({
                            "type": BLOCK_TYPE_TOOL_USE,
                            "id": call.id,
                            "name": call.name,
                            "input": input,
                        }));
                    }
                    if blocks.is_empty() {
                        blocks.push(json!({"type": BLOCK_TYPE_TEXT, "text": ""}));
                    }
                    for block in blocks {
                        push_block(&mut messages, ROLE_ASSISTANT, block);
                    }
                }
                ChatRole::Tool => push_block(
                    &mut messages,
                    ROLE_USER,
                    json!({
                        "type": BLOCK_TYPE_TOOL_RESULT,
                        "tool_use_id": message.tool_call_id.clone().unwrap_or_default(),
                        "content": message.content.clone().unwrap_or_default(),
                    }),
                ),
            }
        }
        let tools = request
            .tools
            .iter()
            .map(|tool| AnthropicTool {
                name: tool.name.clone(),
                description: tool.description.clone(),
                input_schema: tool.parameters.clone(),
            })
            .collect();
        Ok(Self {
            model: request.model.clone(),
            max_tokens,
            system: if system_parts.is_empty() {
                None
            } else {
                Some(system_parts.join("\n\n"))
            },
            messages,
            tools,
            stream: true,
        })
    }
}

fn push_block(messages: &mut Vec<AnthropicMessage>, role: &'static str, block: Value) {
    if let Some(last) = messages.last_mut()
        && last.role == role
    {
        last.content.push(block);
    } else {
        messages.push(AnthropicMessage {
            role,
            content: vec![block],
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Thinking,
    ToolUse,
}

#[derive(Debug)]
struct PendingBlock {
    kind: BlockKind,
    id: String,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
struct AnthropicParser {
    blocks: BTreeMap<usize, PendingBlock>,
    input_tokens: u64,
    output_tokens: u64,
    stop_reason: Option<String>,
    usage_reported: bool,
    saw_payload: bool,
    completed: bool,
}

impl AnthropicParser {
    fn usage(&self) -> TokenUsage {
        TokenUsage {
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
        }
    }

    fn report_usage_if_needed(&mut self, output: &mut Vec<ProviderEvent>) {
        if !self.usage_reported {
            output.push(ProviderEvent::UsageReported(self.usage()));
            self.usage_reported = true;
        }
    }

    fn complete_tool_block(
        index: usize,
        block: PendingBlock,
    ) -> Result<ProviderEvent, ProviderError> {
        if block.kind != BlockKind::ToolUse {
            return Ok(ProviderEvent::ResponseCompleted {
                finish_reason: None,
            });
        }
        if block.name.trim().is_empty() {
            return Err(ProviderError::Protocol(format!(
                "Anthropic 工具调用缺少名称（index={index}）"
            )));
        }
        let arguments = if block.arguments.trim().is_empty() {
            "{}".to_owned()
        } else {
            block.arguments
        };
        Ok(ProviderEvent::ToolCallCompleted {
            index,
            call: ProviderToolCall {
                id: block.id,
                name: block.name,
                arguments,
            },
        })
    }
}

impl SseParser for AnthropicParser {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError> {
        let value: Value = serde_json::from_str(&event.data)
            .map_err(|error| ProviderError::Protocol(format!("Anthropic 事件解析失败：{error}")))?;
        self.saw_payload = true;
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .or(event.event.as_deref())
            .unwrap_or_default();
        let mut output = Vec::new();
        match event_type {
            "message_start" => {
                if let Some(input_tokens) = value
                    .get("message")
                    .and_then(|message| message.get("usage"))
                    .and_then(|usage| usage.get("input_tokens"))
                    .and_then(Value::as_u64)
                {
                    self.input_tokens = input_tokens;
                }
            }
            "content_block_start" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let block = value.get("content_block").cloned().unwrap_or(Value::Null);
                let block_type = block.get("type").and_then(Value::as_str).unwrap_or("text");
                match block_type {
                    BLOCK_TYPE_TOOL_USE => {
                        let id = block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        self.blocks.insert(
                            index,
                            PendingBlock {
                                kind: BlockKind::ToolUse,
                                id: id.clone(),
                                name: name.clone(),
                                arguments: String::new(),
                            },
                        );
                        output.push(ProviderEvent::ToolCallStarted { index, id, name });
                    }
                    "thinking" => {
                        self.blocks.insert(
                            index,
                            PendingBlock {
                                kind: BlockKind::Thinking,
                                id: String::new(),
                                name: String::new(),
                                arguments: String::new(),
                            },
                        );
                    }
                    _ => {
                        self.blocks.insert(
                            index,
                            PendingBlock {
                                kind: BlockKind::Text,
                                id: String::new(),
                                name: String::new(),
                                arguments: String::new(),
                            },
                        );
                    }
                }
            }
            "content_block_delta" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let delta = value.get("delta").cloned().unwrap_or(Value::Null);
                match delta
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                {
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(Value::as_str)
                            && !text.is_empty()
                        {
                            output.push(ProviderEvent::TextDelta(text.to_owned()));
                        }
                    }
                    "thinking_delta" => {
                        if let Some(thinking) = delta.get("thinking").and_then(Value::as_str)
                            && !thinking.is_empty()
                        {
                            output.push(ProviderEvent::ReasoningDelta(thinking.to_owned()));
                        }
                    }
                    "input_json_delta" => {
                        if let Some(partial) = delta.get("partial_json").and_then(Value::as_str)
                            && let Some(block) = self.blocks.get_mut(&index)
                            && block.kind == BlockKind::ToolUse
                        {
                            block.arguments.push_str(partial);
                            output.push(ProviderEvent::ToolCallDelta {
                                index,
                                arguments_delta: partial.to_owned(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(block) = self.blocks.remove(&index)
                    && block.kind == BlockKind::ToolUse
                {
                    output.push(Self::complete_tool_block(index, block)?);
                }
            }
            "message_delta" => {
                if let Some(stop_reason) = value
                    .get("delta")
                    .and_then(|delta| delta.get("stop_reason"))
                    .and_then(Value::as_str)
                {
                    self.stop_reason = Some(stop_reason.to_owned());
                }
                if let Some(output_tokens) = value
                    .get("usage")
                    .and_then(|usage| usage.get("output_tokens"))
                    .and_then(Value::as_u64)
                {
                    self.output_tokens = output_tokens;
                }
                self.report_usage_if_needed(&mut output);
            }
            "message_stop" => {
                self.report_usage_if_needed(&mut output);
                if !self.completed {
                    output.push(ProviderEvent::ResponseCompleted {
                        finish_reason: self.stop_reason.take(),
                    });
                    self.completed = true;
                }
            }
            "error" => {
                let message = value
                    .get("error")
                    .and_then(|error| error.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("未知错误");
                return Err(ProviderError::Protocol(format!(
                    "Anthropic 流错误：{message}"
                )));
            }
            "ping" => {}
            _ => {}
        }
        Ok(output)
    }

    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        if !self.saw_payload {
            return Err(ProviderError::Protocol("Anthropic 流为空".to_owned()));
        }
        let mut output = Vec::new();
        let remaining = std::mem::take(&mut self.blocks);
        for (index, block) in remaining {
            if block.kind == BlockKind::ToolUse {
                output.push(Self::complete_tool_block(index, block)?);
            }
        }
        self.report_usage_if_needed(&mut output);
        if !self.completed {
            output.push(ProviderEvent::ResponseCompleted {
                finish_reason: self.stop_reason.take(),
            });
            self.completed = true;
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{AnthropicParser, AnthropicRequest};
    use crate::harness::provider::sse::{SseEvent, SseParser};
    use crate::harness::provider::{
        ChatMessage, ChatRequest, ProviderEvent, ProviderToolCall, ToolDefinition,
    };

    #[test]
    fn anthropic_request_maps_system_messages_tools_and_tool_results() {
        let request = ChatRequest {
            model: "claude-sonnet-4-5".to_owned(),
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
        let value = serde_json::to_value(
            AnthropicRequest::from_chat_request(&request, 4096).expect("请求映射成功"),
        )
        .expect("请求可序列化");
        assert_eq!(value["model"], "claude-sonnet-4-5");
        assert_eq!(value["system"], "系统提示");
        assert_eq!(value["max_tokens"], 4096);
        assert_eq!(value["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(value["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(value["tools"][0]["input_schema"]["type"], "object");
    }

    #[test]
    fn anthropic_parser_emits_text_tool_calls_and_usage() {
        let mut parser = AnthropicParser::default();
        let events = [
            json!({"type":"message_start","message":{"usage":{"input_tokens":12}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"你好"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_file","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"a.txt\"}"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":6}}),
            json!({"type":"message_stop"}),
        ];
        let mut text = String::new();
        let mut calls = Vec::new();
        let mut usage = None;
        let mut completed = false;
        for message in events {
            for event in parser
                .on_event(SseEvent {
                    event: None,
                    data: message.to_string(),
                })
                .expect("事件解析成功")
            {
                match event {
                    ProviderEvent::TextDelta(delta) => text.push_str(&delta),
                    ProviderEvent::ToolCallCompleted { call, .. } => calls.push(call),
                    ProviderEvent::UsageReported(reported) => usage = Some(reported),
                    ProviderEvent::ResponseCompleted { .. } => completed = true,
                    _ => {}
                }
            }
        }
        let tail = parser.finish().expect("流结束");
        assert_eq!(text, "你好");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "toolu_1");
        assert_eq!(calls[0].arguments, r#"{"path":"a.txt"}"#);
        let usage = usage.expect("用量事件");
        assert_eq!(usage.input_tokens, 12);
        assert_eq!(usage.output_tokens, 6);
        assert!(
            completed
                || tail
                    .iter()
                    .any(|event| matches!(event, ProviderEvent::ResponseCompleted { .. }))
        );
    }
}
