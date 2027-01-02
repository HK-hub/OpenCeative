//! Anthropic Messages 请求体 DTO 与映射。

use serde_json::{Value, json};

use crate::harness::provider::{
    ChatContentPart, ChatMessage, ChatRequest, ChatRole, ProviderError, ReasoningBlock,
    ReasoningKind, StructuredOutputSpec,
};

const ROLE_USER: &str = "user";
const ROLE_ASSISTANT: &str = "assistant";
const BLOCK_TYPE_TEXT: &str = "text";
const BLOCK_TYPE_THINKING: &str = "thinking";
const BLOCK_TYPE_REDACTED_THINKING: &str = "redacted_thinking";
const BLOCK_TYPE_TOOL_USE: &str = "tool_use";
const BLOCK_TYPE_TOOL_RESULT: &str = "tool_result";
const BLOCK_TYPE_IMAGE: &str = "image";
const BLOCK_TYPE_DOCUMENT: &str = "document";
const SOURCE_TYPE_BASE64: &str = "base64";
const SOURCE_TYPE_URL: &str = "url";
const JSON_SCHEMA_TYPE: &str = "json_schema";
const CACHE_CONTROL_EPHEMERAL: &str = "ephemeral";
const NATIVE_WEB_SEARCH_TYPE: &str = "web_search_20250305";
const NATIVE_WEB_SEARCH_NAME: &str = "web_search";
const THINKING_TYPE_ADAPTIVE: &str = "adaptive";
const THINKING_DISPLAY_SUMMARIZED: &str = "summarized";

#[derive(Debug, serde::Serialize)]
pub(super) struct AnthropicRequest {
    model: String,
    max_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<Vec<AnthropicSystemBlock>>,
    messages: Vec<AnthropicMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<AnthropicThinking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_config: Option<AnthropicOutputConfig>,
    stream: bool,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicOutputConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<AnthropicOutputFormat>,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicThinking {
    #[serde(rename = "type")]
    kind: &'static str,
    display: &'static str,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicOutputFormat {
    #[serde(rename = "type")]
    kind: &'static str,
    schema: Value,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicMessage {
    role: &'static str,
    content: Vec<Value>,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicSystemBlock {
    #[serde(rename = "type")]
    kind: &'static str,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_control: Option<AnthropicCacheControl>,
}

#[derive(Debug, Clone, serde::Serialize)]
struct AnthropicCacheControl {
    #[serde(rename = "type")]
    kind: &'static str,
}

impl AnthropicRequest {
    pub(super) fn from_chat_request(
        request: &ChatRequest,
        max_tokens: u64,
        native_web_search: bool,
    ) -> Result<Self, ProviderError> {
        let mut system_parts = Vec::new();
        let mut messages: Vec<AnthropicMessage> = Vec::new();
        for message in &request.messages {
            match message.role {
                ChatRole::System => {
                    system_parts.push(message.text_lossy());
                }
                ChatRole::User => {
                    for block in anthropic_user_blocks(message)? {
                        push_block(&mut messages, ROLE_USER, block);
                    }
                }
                ChatRole::Assistant => push_assistant_blocks(message, &mut messages)?,
                ChatRole::Tool => {
                    let text_only = message
                        .content
                        .iter()
                        .all(|part| matches!(part, ChatContentPart::Text { .. }));
                    let content = if text_only {
                        json!(message.text_lossy())
                    } else {
                        Value::Array(anthropic_user_blocks(message)?)
                    };
                    push_block(
                        &mut messages,
                        ROLE_USER,
                        json!({
                            "type": BLOCK_TYPE_TOOL_RESULT,
                            "tool_use_id": message.tool_call_id.clone().unwrap_or_default(),
                            "content": content,
                        }),
                    );
                }
            }
        }
        let cache_enabled = request
            .prompt_cache
            .as_ref()
            .is_some_and(|plan| plan.stable_prefix);
        let tools = anthropic_tools(&request.tools, native_web_search, cache_enabled);
        let format = match &request.structured_output {
            Some(spec) => {
                spec.validate()?;
                Some(AnthropicOutputFormat::from_spec(spec))
            }
            None => None,
        };
        let effort = request
            .reasoning_effort
            .as_deref()
            .map(anthropic_effort)
            .transpose()?
            .flatten();
        let thinking = effort.map(|_| AnthropicThinking {
            kind: THINKING_TYPE_ADAPTIVE,
            display: THINKING_DISPLAY_SUMMARIZED,
        });
        let output_config = (effort.is_some() || format.is_some())
            .then_some(AnthropicOutputConfig { effort, format });
        Ok(Self {
            model: request.model.clone(),
            max_tokens,
            system: (!system_parts.is_empty()).then(|| {
                vec![AnthropicSystemBlock {
                    kind: BLOCK_TYPE_TEXT,
                    text: system_parts.join("\n\n"),
                    cache_control: cache_enabled.then_some(AnthropicCacheControl {
                        kind: CACHE_CONTROL_EPHEMERAL,
                    }),
                }]
            }),
            messages,
            tools,
            thinking,
            output_config,
            stream: true,
        })
    }

    /// 生成官方 count_tokens 端点的最小请求体。
    pub(super) fn count_tokens_body(&self) -> Result<Value, ProviderError> {
        let mut value = serde_json::to_value(self).map_err(|error| {
            ProviderError::Protocol(format!("Anthropic 请求序列化失败：{error}"))
        })?;
        if let Some(object) = value.as_object_mut() {
            object.remove("max_tokens");
            object.remove("stream");
            object.remove("output_config");
            object.remove("thinking");
        }
        Ok(value)
    }
}

fn anthropic_tools(
    definitions: &[crate::harness::provider::ToolDefinition],
    native_web_search: bool,
    cache_enabled: bool,
) -> Vec<Value> {
    let mut tools: Vec<Value> = definitions
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": tool.parameters,
            })
        })
        .collect();
    if cache_enabled && let Some(Value::Object(object)) = tools.last_mut() {
        object.insert(
            "cache_control".to_owned(),
            json!({"type": CACHE_CONTROL_EPHEMERAL}),
        );
    }
    if native_web_search {
        tools.insert(
            0,
            json!({"type": NATIVE_WEB_SEARCH_TYPE, "name": NATIVE_WEB_SEARCH_NAME}),
        );
    }
    tools
}

impl AnthropicOutputFormat {
    fn from_spec(spec: &StructuredOutputSpec) -> Self {
        Self {
            kind: JSON_SCHEMA_TYPE,
            schema: spec.schema.clone(),
        }
    }
}

/// 将项目推理强度映射到 Anthropic `output_config.effort`；`minimal` 映射为官方最低档 `low`。
fn anthropic_effort(raw: &str) -> Result<Option<&'static str>, ProviderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let effort = match trimmed.to_ascii_lowercase().as_str() {
        "minimal" | "low" => "low",
        "medium" => "medium",
        "high" => "high",
        "xhigh" => "xhigh",
        "max" => "max",
        other => {
            return Err(ProviderError::InvalidRequest(format!(
                "不支持的 Anthropic 推理强度：{other}"
            )));
        }
    };
    Ok(Some(effort))
}

fn anthropic_user_blocks(message: &ChatMessage) -> Result<Vec<Value>, ProviderError> {
    let mut blocks = Vec::with_capacity(message.content.len());
    for part in &message.content {
        match part {
            ChatContentPart::Text { text } => {
                blocks.push(json!({"type": BLOCK_TYPE_TEXT, "text": text}));
            }
            ChatContentPart::Image { url, .. } => {
                blocks.push(json!({
                    "type": BLOCK_TYPE_IMAGE,
                    "source": image_source(url)?,
                }));
            }
            ChatContentPart::File {
                name,
                mime_type,
                data_base64,
            } => {
                let mut block = serde_json::Map::new();
                block.insert("type".to_owned(), json!(BLOCK_TYPE_DOCUMENT));
                block.insert(
                    "source".to_owned(),
                    json!({
                        "type": SOURCE_TYPE_BASE64,
                        "media_type": mime_type,
                        "data": data_base64,
                    }),
                );
                if let Some(name) = name {
                    block.insert("title".to_owned(), json!(name));
                }
                blocks.push(Value::Object(block));
            }
        }
    }
    if blocks.is_empty() {
        blocks.push(json!({"type": BLOCK_TYPE_TEXT, "text": ""}));
    }
    Ok(blocks)
}

fn image_source(url: &str) -> Result<Value, ProviderError> {
    if url.starts_with("data:") {
        let Some((header, data)) = url.split_once(',') else {
            return Err(ProviderError::InvalidRequest(
                "图片 data URL 缺少逗号分隔符".to_owned(),
            ));
        };
        let media_type = header
            .strip_prefix("data:")
            .and_then(|value| value.strip_suffix(";base64"))
            .ok_or_else(|| {
                ProviderError::InvalidRequest("图片 data URL 必须为 base64 编码".to_owned())
            })?;
        return Ok(json!({
            "type": SOURCE_TYPE_BASE64,
            "media_type": media_type,
            "data": data,
        }));
    }
    Ok(json!({"type": SOURCE_TYPE_URL, "url": url}))
}

fn push_assistant_blocks(
    message: &ChatMessage,
    messages: &mut Vec<AnthropicMessage>,
) -> Result<(), ProviderError> {
    let mut blocks = Vec::new();
    for reasoning in &message.reasoning {
        if let Some(block) = reasoning_block(reasoning) {
            blocks.push(block);
        }
    }
    for part in &message.content {
        match part {
            ChatContentPart::Text { text } if !text.is_empty() => {
                blocks.push(json!({"type": BLOCK_TYPE_TEXT, "text": text}));
            }
            ChatContentPart::Text { .. } => {}
            ChatContentPart::Image { .. } | ChatContentPart::File { .. } => {
                return Err(ProviderError::InvalidRequest(
                    "Anthropic 仅用户消息支持图片/文件内容块".to_owned(),
                ));
            }
        }
    }
    for call in &message.tool_calls {
        let input: Value = serde_json::from_str(&call.arguments).map_err(|error| {
            ProviderError::Protocol(format!("Anthropic 工具参数不是合法 JSON：{error}"))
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
        push_block(messages, ROLE_ASSISTANT, block);
    }
    Ok(())
}

fn reasoning_block(reasoning: &ReasoningBlock) -> Option<Value> {
    match reasoning.kind {
        ReasoningKind::Text => {
            if reasoning.text.is_empty() && reasoning.signature.is_none() {
                return None;
            }
            Some(json!({
                "type": BLOCK_TYPE_THINKING,
                "thinking": reasoning.text,
                "signature": reasoning.signature.clone().unwrap_or_default(),
            }))
        }
        ReasoningKind::Redacted => reasoning
            .encrypted_content
            .as_ref()
            .filter(|data| !data.is_empty())
            .map(|data| {
                json!({
                    "type": BLOCK_TYPE_REDACTED_THINKING,
                    "data": data,
                })
            }),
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
