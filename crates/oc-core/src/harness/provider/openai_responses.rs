//! OpenAI Responses API 协议适配器。
//!
//! 将统一 [`ChatRequest`] 映射为 `/responses` 的 `input`/`instructions`/
//! `tools` 结构，并把 Responses 事件流归一化为 [`ProviderEvent`]。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::harness::execution::CancelToken;
use crate::harness::provider::sse::{SseEvent, SseParser, sse_provider_stream};
use crate::harness::provider::transport::{
    HttpTransport, ReqwestTransport, join_url, request_body, send_json,
};
use crate::harness::provider::{
    ChatProvider, ChatRequest, ChatRole, ProviderConfig, ProviderError, ProviderEvent,
    ProviderFactory, ProviderFuture, ProviderProtocol, ProviderStream, ProviderToolCall,
    TokenUsage,
};

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
const RESPONSES_PATH: &str = "/responses";
const AUTHORIZATION_HEADER: &str = "Authorization";
const ACCEPT_HEADER: &str = "Accept";
const CONTENT_TYPE_HEADER: &str = "Content-Type";
const SSE_CONTENT_TYPE: &str = "text/event-stream";
const JSON_CONTENT_TYPE: &str = "application/json";
const EVENT_RESPONSE_CREATED: &str = "response.created";
const EVENT_OUTPUT_TEXT_DELTA: &str = "response.output_text.delta";
const EVENT_REASONING_SUMMARY_DELTA: &str = "response.reasoning_summary_text.delta";
const EVENT_REASONING_TEXT_DELTA: &str = "response.reasoning_text.delta";
const EVENT_OUTPUT_ITEM_ADDED: &str = "response.output_item.added";
const EVENT_OUTPUT_ITEM_DONE: &str = "response.output_item.done";
const EVENT_FUNCTION_ARGUMENTS_DELTA: &str = "response.function_call_arguments.delta";
const EVENT_FUNCTION_ARGUMENTS_DONE: &str = "response.function_call_arguments.done";
const EVENT_RESPONSE_COMPLETED: &str = "response.completed";
const EVENT_RESPONSE_INCOMPLETE: &str = "response.incomplete";
const EVENT_RESPONSE_FAILED: &str = "response.failed";
const EVENT_ERROR: &str = "error";
const ITEM_TYPE_FUNCTION_CALL: &str = "function_call";

/// OpenAI Responses 适配器配置。
#[derive(Clone)]
pub struct OpenAiResponsesConfig {
    base_url: String,
    api_key: String,
}

impl fmt::Debug for OpenAiResponsesConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiResponsesConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

impl OpenAiResponsesConfig {
    /// 使用默认 OpenAI 端点创建配置。
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            base_url: DEFAULT_OPENAI_BASE_URL.to_owned(),
            api_key: api_key.into(),
        }
    }

    /// 覆盖 base URL。
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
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
        Ok(Self { transport, config })
    }
}

impl ChatProvider for OpenAiResponsesProvider {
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
            let wire_request = ResponsesRequest::from_chat_request(&request);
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
        };
        Ok(Arc::new(OpenAiResponsesProvider::new(responses_config)?))
    }
}

#[derive(Debug, serde::Serialize)]
struct ResponsesRequest {
    model: String,
    input: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
}

impl ResponsesRequest {
    fn from_chat_request(request: &ChatRequest) -> Self {
        let mut instructions = Vec::new();
        let mut input = Vec::new();
        for message in &request.messages {
            match message.role {
                ChatRole::System => {
                    if let Some(content) = &message.content {
                        instructions.push(content.clone());
                    }
                }
                ChatRole::User => input.push(json!({
                    "role": "user",
                    "content": [{"type": "input_text", "text": message.content.clone().unwrap_or_default()}],
                })),
                ChatRole::Assistant => {
                    if let Some(content) = &message.content
                        && !content.is_empty()
                    {
                        input.push(json!({
                            "role": "assistant",
                            "content": [{"type": "output_text", "text": content}],
                        }));
                    }
                    for call in &message.tool_calls {
                        input.push(json!({
                            "type": ITEM_TYPE_FUNCTION_CALL,
                            "call_id": call.id,
                            "name": call.name,
                            "arguments": call.arguments,
                        }));
                    }
                }
                ChatRole::Tool => input.push(json!({
                    "type": "function_call_output",
                    "call_id": message.tool_call_id.clone().unwrap_or_default(),
                    "output": message.content.clone().unwrap_or_default(),
                })),
            }
        }
        let tools = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                })
            })
            .collect();
        Self {
            model: request.model.clone(),
            input,
            tools,
            stream: true,
            instructions: if instructions.is_empty() {
                None
            } else {
                Some(instructions.join("\n\n"))
            },
        }
    }
}

#[derive(Debug, Clone, Default)]
struct PendingCall {
    index: usize,
    call_id: String,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
struct ResponsesParser {
    calls: BTreeMap<String, PendingCall>,
    order: Vec<String>,
    completed: BTreeSet<String>,
    next_index: usize,
    saw_payload: bool,
    completion_emitted: bool,
}

impl ResponsesParser {
    fn item_key(value: &Value) -> Option<String> {
        value
            .get("item_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                value
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|index| format!("index:{index}"))
            })
    }

    fn item_key_from_item(value: &Value, item: &Value) -> String {
        item.get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                value
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|index| format!("index:{index}"))
            })
            .unwrap_or_else(|| item.to_string())
    }

    fn complete_call(
        &mut self,
        key: &str,
        output: &mut Vec<ProviderEvent>,
    ) -> Result<(), ProviderError> {
        let Some(call) = self.calls.get(key).cloned() else {
            return Ok(());
        };
        if self.completed.contains(key) {
            return Ok(());
        }
        if call.name.trim().is_empty() {
            return Err(ProviderError::Protocol(
                "OpenAI Responses 工具调用缺少名称".to_owned(),
            ));
        }
        self.completed.insert(key.to_owned());
        output.push(ProviderEvent::ToolCallCompleted {
            index: call.index,
            call: ProviderToolCall {
                id: call.call_id,
                name: call.name,
                arguments: call.arguments,
            },
        });
        Ok(())
    }
}

impl SseParser for ResponsesParser {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError> {
        let value: Value = serde_json::from_str(&event.data).map_err(|error| {
            ProviderError::Protocol(format!("OpenAI Responses 事件解析失败：{error}"))
        })?;
        self.saw_payload = true;
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut output = Vec::new();
        match event_type {
            EVENT_RESPONSE_CREATED => {}
            EVENT_OUTPUT_TEXT_DELTA => {
                if let Some(delta) = value.get("delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    output.push(ProviderEvent::TextDelta(delta.to_owned()));
                }
            }
            EVENT_REASONING_SUMMARY_DELTA | EVENT_REASONING_TEXT_DELTA => {
                if let Some(delta) = value.get("delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    output.push(ProviderEvent::ReasoningDelta(delta.to_owned()));
                }
            }
            EVENT_OUTPUT_ITEM_ADDED => {
                let item = value.get("item").cloned().unwrap_or(Value::Null);
                if item.get("type").and_then(Value::as_str) == Some(ITEM_TYPE_FUNCTION_CALL) {
                    let key = Self::item_key_from_item(&value, &item);
                    let index = value
                        .get("output_index")
                        .and_then(Value::as_u64)
                        .map(|index| index as usize)
                        .unwrap_or_else(|| {
                            let index = self.next_index;
                            self.next_index += 1;
                            index
                        });
                    let call_id = item
                        .get("call_id")
                        .and_then(Value::as_str)
                        .or_else(|| item.get("id").and_then(Value::as_str))
                        .unwrap_or_default()
                        .to_owned();
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let arguments = item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    if !self.calls.contains_key(&key) {
                        self.calls.insert(
                            key.clone(),
                            PendingCall {
                                index,
                                call_id: call_id.clone(),
                                name: name.clone(),
                                arguments,
                            },
                        );
                        self.order.push(key);
                    }
                    output.push(ProviderEvent::ToolCallStarted {
                        index,
                        id: call_id,
                        name,
                    });
                }
            }
            EVENT_FUNCTION_ARGUMENTS_DELTA => {
                if let (Some(key), Some(delta)) = (
                    Self::item_key(&value),
                    value.get("delta").and_then(Value::as_str),
                ) && let Some(call) = self.calls.get_mut(&key)
                {
                    call.arguments.push_str(delta);
                    output.push(ProviderEvent::ToolCallDelta {
                        index: call.index,
                        arguments_delta: delta.to_owned(),
                    });
                }
            }
            EVENT_FUNCTION_ARGUMENTS_DONE => {
                if let Some(key) = Self::item_key(&value)
                    && let Some(arguments) = value.get("arguments").and_then(Value::as_str)
                    && let Some(call) = self.calls.get_mut(&key)
                    && call.arguments.is_empty()
                {
                    call.arguments = arguments.to_owned();
                }
            }
            EVENT_OUTPUT_ITEM_DONE => {
                let item = value.get("item").cloned().unwrap_or(Value::Null);
                if item.get("type").and_then(Value::as_str) == Some(ITEM_TYPE_FUNCTION_CALL) {
                    let key = Self::item_key_from_item(&value, &item);
                    let final_arguments = item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .filter(|arguments| !arguments.is_empty())
                        .map(str::to_owned);
                    if !self.calls.contains_key(&key) {
                        let call_id = item
                            .get("call_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let index = self.next_index;
                        self.next_index += 1;
                        self.order.push(key.clone());
                        self.calls.insert(
                            key.clone(),
                            PendingCall {
                                index,
                                call_id,
                                name,
                                arguments: final_arguments.clone().unwrap_or_default(),
                            },
                        );
                    } else if let Some(call) = self.calls.get_mut(&key)
                        && let Some(arguments) = final_arguments
                    {
                        call.arguments = arguments;
                    }
                    self.complete_call(&key, &mut output)?;
                }
            }
            EVENT_RESPONSE_COMPLETED => {
                if let Some(usage) = value
                    .get("response")
                    .and_then(|response| response.get("usage"))
                {
                    let usage = TokenUsage {
                        input_tokens: usage
                            .get("input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                        output_tokens: usage
                            .get("output_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                    };
                    output.push(ProviderEvent::UsageReported(usage));
                }
                if !self.completion_emitted {
                    output.push(ProviderEvent::ResponseCompleted {
                        finish_reason: None,
                    });
                    self.completion_emitted = true;
                }
            }
            EVENT_RESPONSE_INCOMPLETE => {
                if !self.completion_emitted {
                    output.push(ProviderEvent::ResponseCompleted {
                        finish_reason: Some("incomplete".to_owned()),
                    });
                    self.completion_emitted = true;
                }
            }
            EVENT_RESPONSE_FAILED => {
                let message = value
                    .get("response")
                    .and_then(|response| response.get("error"))
                    .and_then(|error| error.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("Responses 请求失败");
                return Err(ProviderError::Protocol(format!(
                    "OpenAI Responses 失败：{message}"
                )));
            }
            EVENT_ERROR => {
                let message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("未知错误");
                return Err(ProviderError::Protocol(format!(
                    "OpenAI Responses 错误：{message}"
                )));
            }
            _ => {}
        }
        Ok(output)
    }

    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        if !self.saw_payload {
            return Err(ProviderError::Protocol(
                "OpenAI Responses 流为空".to_owned(),
            ));
        }
        let mut output = Vec::new();
        let keys = self.order.clone();
        for key in keys {
            self.complete_call(&key, &mut output)?;
        }
        if !self.completion_emitted {
            output.push(ProviderEvent::ResponseCompleted {
                finish_reason: None,
            });
            self.completion_emitted = true;
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ResponsesParser, ResponsesRequest};
    use crate::harness::provider::sse::{SseEvent, SseParser};
    use crate::harness::provider::{
        ChatMessage, ChatRequest, ProviderEvent, ProviderToolCall, ToolDefinition,
    };

    #[test]
    fn responses_request_maps_messages_tools_and_instructions() {
        let request = ChatRequest {
            model: "gpt-4.1".to_owned(),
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
        let value = serde_json::to_value(ResponsesRequest::from_chat_request(&request))
            .expect("请求可序列化");
        assert_eq!(value["model"], "gpt-4.1");
        assert_eq!(value["instructions"], "系统提示");
        assert_eq!(value["stream"], true);
        assert_eq!(value["input"][1]["type"], "function_call");
        assert_eq!(value["input"][2]["type"], "function_call_output");
        assert_eq!(value["tools"][0]["name"], "read_file");
    }

    #[test]
    fn responses_parser_emits_text_tool_calls_usage_and_completion() {
        let mut parser = ResponsesParser::default();
        let events = [
            json!({"type":"response.created"}),
            json!({"type":"response.output_text.delta","delta":"你"}),
            json!({"type":"response.output_text.delta","delta":"好"}),
            json!({"type":"response.output_item.added","output_index":0,"item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":""}}),
            json!({"type":"response.function_call_arguments.delta","item_id":"fc_1","delta":"{\"path\":"}),
            json!({"type":"response.function_call_arguments.delta","item_id":"fc_1","delta":"\"a.txt\"}"}),
            json!({"type":"response.output_item.done","output_index":0,"item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":"{\"path\":\"a.txt\"}"}}),
            json!({"type":"response.completed","response":{"usage":{"input_tokens":8,"output_tokens":4}}}),
        ];
        let mut text = String::new();
        let mut calls = Vec::new();
        let mut usage = None;
        for value in events {
            for event in parser
                .on_event(SseEvent {
                    event: None,
                    data: value.to_string(),
                })
                .expect("事件解析成功")
            {
                match event {
                    ProviderEvent::TextDelta(delta) => text.push_str(&delta),
                    ProviderEvent::ToolCallCompleted { call, .. } => calls.push(call),
                    ProviderEvent::UsageReported(reported) => usage = Some(reported),
                    _ => {}
                }
            }
        }
        let _tail = parser.finish().expect("结束");
        assert_eq!(usage.expect("用量事件").input_tokens, 8);
        assert_eq!(text, "你好");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].arguments, r#"{"path":"a.txt"}"#);
    }
}
