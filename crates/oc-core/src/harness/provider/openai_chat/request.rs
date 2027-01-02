//! OpenAI Chat Completions 请求体 DTO 与映射。

use serde_json::Value;

use crate::harness::provider::{
    ChatContentPart, ChatMessage, ChatRequest, ChatRole, ImageDetail, ProviderError,
    ProviderToolCall, StructuredOutputSpec, ToolDefinition,
};

const OPENAI_FUNCTION_TYPE: &str = "function";
const OPENAI_JSON_SCHEMA_TYPE: &str = "json_schema";
const INCLUDE_USAGE: bool = true;

#[derive(Debug, serde::Serialize)]
pub(super) struct OpenAiChatRequest {
    model: String,
    messages: Vec<OpenAiMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<OpenAiTool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<OpenAiResponseFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_completion_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    web_search_options: Option<Value>,
    stream_options: OpenAiStreamOptions,
    stream: bool,
}

impl OpenAiChatRequest {
    pub(super) fn from_chat_request(
        request: &ChatRequest,
        native_web_search: bool,
    ) -> Result<Self, ProviderError> {
        let response_format = match &request.structured_output {
            Some(spec) => {
                spec.validate()?;
                Some(OpenAiResponseFormat::from_spec(spec))
            }
            None => None,
        };
        Ok(Self {
            model: request.model.clone(),
            messages: messages_from_request(&request.messages)?,
            tools: request
                .tools
                .iter()
                .map(OpenAiTool::from_definition)
                .collect(),
            response_format,
            prompt_cache_key: request
                .prompt_cache
                .as_ref()
                .and_then(|plan| plan.key.clone()),
            max_completion_tokens: request.max_output_tokens,
            reasoning_effort: reasoning_effort(request),
            web_search_options: native_web_search.then(|| serde_json::json!({})),
            stream_options: OpenAiStreamOptions {
                include_usage: INCLUDE_USAGE,
            },
            stream: true,
        })
    }
}

/// 推理强度覆盖；空字符串与 `None` 均视为不发送（使用模型默认值）。
fn reasoning_effort(request: &ChatRequest) -> Option<String> {
    request
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

#[derive(Debug, serde::Serialize)]
struct OpenAiStreamOptions {
    include_usage: bool,
}

#[derive(Debug, serde::Serialize)]
struct OpenAiResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
    json_schema: OpenAiJsonSchema,
}

impl OpenAiResponseFormat {
    fn from_spec(spec: &StructuredOutputSpec) -> Self {
        Self {
            kind: OPENAI_JSON_SCHEMA_TYPE,
            json_schema: OpenAiJsonSchema {
                name: spec.name.clone(),
                description: spec.description.clone(),
                schema: spec.schema.clone(),
                strict: spec.strict,
            },
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct OpenAiJsonSchema {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    schema: Value,
    strict: bool,
}

#[derive(Debug, serde::Serialize)]
struct OpenAiMessage {
    role: ChatRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_content: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<OpenAiToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
}

impl OpenAiMessage {
    fn from_chat_message(message: &ChatMessage) -> Result<Self, ProviderError> {
        let content = openai_content(message)?;
        Ok(Self {
            role: message.role,
            content,
            reasoning_content: message.reasoning_text(),
            tool_calls: message
                .tool_calls
                .iter()
                .map(OpenAiToolCall::from_call)
                .collect(),
            tool_call_id: message.tool_call_id.clone(),
        })
    }

    fn user_parts(parts: Vec<Value>) -> Self {
        Self {
            role: ChatRole::User,
            content: Some(Value::Array(parts)),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }
}

fn messages_from_request(messages: &[ChatMessage]) -> Result<Vec<OpenAiMessage>, ProviderError> {
    let mut output = Vec::with_capacity(messages.len());
    for message in messages {
        let has_media = message
            .content
            .iter()
            .any(|part| !matches!(part, ChatContentPart::Text { .. }));
        if message.role != ChatRole::Tool || !has_media {
            output.push(OpenAiMessage::from_chat_message(message)?);
            continue;
        }
        let call_id = message.tool_call_id.clone().unwrap_or_default();
        output.push(OpenAiMessage {
            role: ChatRole::Tool,
            content: Some(Value::String(message.text_lossy())),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: Some(call_id.clone()),
        });
        let mut parts = vec![serde_json::json!({
            "type": "text",
            "text": format!("[tool_result {call_id} 的附件]"),
        })];
        for part in &message.content {
            match part {
                ChatContentPart::Text { .. } => {}
                ChatContentPart::Image { url, detail } => {
                    let mut image = serde_json::Map::new();
                    image.insert("url".to_owned(), Value::String(url.clone()));
                    if let Some(detail) = detail {
                        image.insert(
                            "detail".to_owned(),
                            Value::String(image_detail_label(*detail).to_owned()),
                        );
                    }
                    parts.push(serde_json::json!({
                        "type": "image_url",
                        "image_url": Value::Object(image),
                    }));
                }
                ChatContentPart::File {
                    name, mime_type, ..
                } => {
                    let label = name.clone().unwrap_or_else(|| "attachment".to_owned());
                    parts.push(serde_json::json!({
                        "type": "text",
                        "text": format!("[文件附件 {label}（{mime_type}）无法在 openai_chat 协议内联]"),
                    }));
                }
            }
        }
        output.push(OpenAiMessage::user_parts(parts));
    }
    Ok(output)
}

fn openai_content(message: &ChatMessage) -> Result<Option<Value>, ProviderError> {
    if message.content.is_empty() {
        return Ok(None);
    }
    let text_only = message
        .content
        .iter()
        .all(|part| matches!(part, ChatContentPart::Text { .. }));
    if text_only {
        return Ok(Some(Value::String(message.text_lossy())));
    }
    if message.role != ChatRole::User {
        return Err(ProviderError::InvalidRequest(
            "OpenAI Chat 仅用户消息支持多模态内容块".to_owned(),
        ));
    }
    let mut parts = Vec::with_capacity(message.content.len());
    for part in &message.content {
        match part {
            ChatContentPart::Text { text } => {
                parts.push(serde_json::json!({"type": "text", "text": text}));
            }
            ChatContentPart::Image { url, detail } => {
                let mut image = serde_json::Map::new();
                image.insert("url".to_owned(), Value::String(url.clone()));
                if let Some(detail) = detail {
                    image.insert(
                        "detail".to_owned(),
                        Value::String(image_detail_label(*detail).to_owned()),
                    );
                }
                parts.push(serde_json::json!({
                    "type": "image_url",
                    "image_url": Value::Object(image),
                }));
            }
            ChatContentPart::File { .. } => {
                return Err(ProviderError::InvalidRequest(
                    "OpenAI Chat 协议不支持内联文件块，请改用 openai_responses 或 anthropic_messages"
                        .to_owned(),
                ));
            }
        }
    }
    Ok(Some(Value::Array(parts)))
}

fn image_detail_label(detail: ImageDetail) -> &'static str {
    match detail {
        ImageDetail::Auto => "auto",
        ImageDetail::Low => "low",
        ImageDetail::High => "high",
    }
}

#[derive(Debug, serde::Serialize)]
struct OpenAiToolCall {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    function: OpenAiFunctionCall,
}

impl OpenAiToolCall {
    fn from_call(call: &ProviderToolCall) -> Self {
        Self {
            id: call.id.clone(),
            kind: OPENAI_FUNCTION_TYPE.to_owned(),
            function: OpenAiFunctionCall {
                name: call.name.clone(),
                arguments: call.arguments.clone(),
            },
        }
    }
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
