//! OpenAI Chat Completions 请求体 DTO 与映射。

use serde_json::Value;

use crate::harness::provider::{
    ChatMessage, ChatRequest, ChatRole, ProviderToolCall, ToolDefinition,
};

const OPENAI_FUNCTION_TYPE: &str = "function";

#[derive(Debug, serde::Serialize)]
pub(super) struct OpenAiChatRequest {
    model: String,
    messages: Vec<OpenAiMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<OpenAiTool>,
    stream: bool,
}

impl OpenAiChatRequest {
    pub(super) fn from_chat_request(request: &ChatRequest) -> Self {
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
                .map(OpenAiToolCall::from_call)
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
