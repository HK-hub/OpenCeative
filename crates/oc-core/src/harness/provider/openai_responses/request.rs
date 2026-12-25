//! OpenAI Responses 请求体 DTO 与映射。

use serde_json::{Value, json};

use crate::harness::provider::{ChatRequest, ChatRole};

use super::ITEM_TYPE_FUNCTION_CALL;

#[derive(Debug, serde::Serialize)]
pub(super) struct ResponsesRequest {
    model: String,
    input: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
}

impl ResponsesRequest {
    pub(super) fn from_chat_request(request: &ChatRequest) -> Self {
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
                    push_assistant_input(message, &mut input);
                }
                ChatRole::Tool => input.push(json!({
                    "type": "function_call_output",
                    "call_id": message.tool_call_id.clone().unwrap_or_default(),
                    "output": message.content.clone().unwrap_or_default(),
                })),
            }
        }
        let tools = request.tools.iter().map(tool_to_value).collect();
        Self {
            model: request.model.clone(),
            input,
            tools,
            stream: true,
            instructions: (!instructions.is_empty()).then(|| instructions.join("\n\n")),
        }
    }
}

fn push_assistant_input(message: &crate::harness::provider::ChatMessage, input: &mut Vec<Value>) {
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

fn tool_to_value(tool: &crate::harness::provider::ToolDefinition) -> Value {
    json!({
        "type": "function",
        "name": tool.name,
        "description": tool.description,
        "parameters": tool.parameters,
    })
}
