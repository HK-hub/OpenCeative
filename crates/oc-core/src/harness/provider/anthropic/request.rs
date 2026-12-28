//! Anthropic Messages 请求体 DTO 与映射。

use serde_json::{Value, json};

use crate::harness::provider::{
    ChatRequest, ChatRole, ProviderError, ReasoningBlock, ReasoningKind, StructuredOutputSpec,
};

const ROLE_USER: &str = "user";
const ROLE_ASSISTANT: &str = "assistant";
const BLOCK_TYPE_TEXT: &str = "text";
const BLOCK_TYPE_THINKING: &str = "thinking";
const BLOCK_TYPE_REDACTED_THINKING: &str = "redacted_thinking";
const BLOCK_TYPE_TOOL_USE: &str = "tool_use";
const BLOCK_TYPE_TOOL_RESULT: &str = "tool_result";
const JSON_SCHEMA_TYPE: &str = "json_schema";
const CACHE_CONTROL_EPHEMERAL: &str = "ephemeral";

#[derive(Debug, serde::Serialize)]
pub(super) struct AnthropicRequest {
    model: String,
    max_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<Vec<AnthropicSystemBlock>>,
    messages: Vec<AnthropicMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<AnthropicTool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_config: Option<AnthropicOutputConfig>,
    stream: bool,
}

#[derive(Debug, serde::Serialize)]
struct AnthropicOutputConfig {
    format: AnthropicOutputFormat,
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

#[derive(Debug, serde::Serialize)]
struct AnthropicTool {
    name: String,
    description: String,
    input_schema: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_control: Option<AnthropicCacheControl>,
}

impl AnthropicRequest {
    pub(super) fn from_chat_request(
        request: &ChatRequest,
        max_tokens: u64,
    ) -> Result<Self, ProviderError> {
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
                ChatRole::Assistant => push_assistant_blocks(message, &mut messages)?,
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
        let cache_enabled = request
            .prompt_cache
            .as_ref()
            .is_some_and(|plan| plan.stable_prefix);
        let mut tools: Vec<AnthropicTool> = request
            .tools
            .iter()
            .map(|tool| AnthropicTool {
                name: tool.name.clone(),
                description: tool.description.clone(),
                input_schema: tool.parameters.clone(),
                cache_control: None,
            })
            .collect();
        if cache_enabled && let Some(last_tool) = tools.last_mut() {
            last_tool.cache_control = Some(AnthropicCacheControl {
                kind: CACHE_CONTROL_EPHEMERAL,
            });
        }
        let output_config = match &request.structured_output {
            Some(spec) => {
                spec.validate()?;
                Some(AnthropicOutputConfig::from_spec(spec))
            }
            None => None,
        };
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
        }
        Ok(value)
    }
}

impl AnthropicOutputConfig {
    fn from_spec(spec: &StructuredOutputSpec) -> Self {
        Self {
            format: AnthropicOutputFormat {
                kind: JSON_SCHEMA_TYPE,
                schema: spec.schema.clone(),
            },
        }
    }
}

fn push_assistant_blocks(
    message: &crate::harness::provider::ChatMessage,
    messages: &mut Vec<AnthropicMessage>,
) -> Result<(), ProviderError> {
    let mut blocks = Vec::new();
    for reasoning in &message.reasoning {
        if let Some(block) = reasoning_block(reasoning) {
            blocks.push(block);
        }
    }
    if let Some(content) = &message.content
        && !content.is_empty()
    {
        blocks.push(json!({"type": BLOCK_TYPE_TEXT, "text": content}));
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
