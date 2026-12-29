//! OpenAI Chat Completions 请求体 DTO 与映射。

use serde_json::Value;

use crate::harness::provider::{
    ChatMessage, ChatRequest, ChatRole, ProviderError, ProviderToolCall, StructuredOutputSpec,
    ToolDefinition,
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
    stream_options: OpenAiStreamOptions,
    stream: bool,
}

impl OpenAiChatRequest {
    pub(super) fn from_chat_request(request: &ChatRequest) -> Result<Self, ProviderError> {
        let response_format = match &request.structured_output {
            Some(spec) => {
                spec.validate()?;
                Some(OpenAiResponseFormat::from_spec(spec))
            }
            None => None,
        };
        Ok(Self {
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
            response_format,
            prompt_cache_key: request
                .prompt_cache
                .as_ref()
                .and_then(|plan| plan.key.clone()),
            max_completion_tokens: request.max_output_tokens,
            stream_options: OpenAiStreamOptions {
                include_usage: INCLUDE_USAGE,
            },
            stream: true,
        })
    }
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
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_content: Option<String>,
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
            reasoning_content: message.reasoning_text(),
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
