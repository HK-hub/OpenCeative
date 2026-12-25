//! Anthropic Messages 请求体 DTO 与映射。

use serde_json::{Value, json};

use crate::harness::provider::{ChatRequest, ChatRole, ProviderError};

const ROLE_USER: &str = "user";
const ROLE_ASSISTANT: &str = "assistant";
const BLOCK_TYPE_TEXT: &str = "text";
const BLOCK_TYPE_TOOL_USE: &str = "tool_use";
const BLOCK_TYPE_TOOL_RESULT: &str = "tool_result";

#[derive(Debug, serde::Serialize)]
pub(super) struct AnthropicRequest {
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
            system: (!system_parts.is_empty()).then(|| system_parts.join("\n\n")),
            messages,
            tools,
            stream: true,
        })
    }
}

fn push_assistant_blocks(
    message: &crate::harness::provider::ChatMessage,
    messages: &mut Vec<AnthropicMessage>,
) -> Result<(), ProviderError> {
    let mut blocks = Vec::new();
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
