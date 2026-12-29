//! OpenAI Responses 请求体 DTO 与映射。

use serde_json::{Value, json};

use crate::harness::provider::{
    ChatRequest, ChatRole, ProviderError, ReasoningBlock, ReasoningKind, StructuredOutputSpec,
};

use super::ITEM_TYPE_FUNCTION_CALL;

const ITEM_TYPE_REASONING: &str = "reasoning";
const SUMMARY_TEXT_TYPE: &str = "summary_text";
const INCLUDE_REASONING_CIPHERTEXT: &str = "reasoning.encrypted_content";
const JSON_SCHEMA_TYPE: &str = "json_schema";

#[derive(Debug, serde::Serialize)]
pub(super) struct ResponsesRequest {
    model: String,
    input: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<ResponsesText>,
    include: Vec<&'static str>,
}

impl ResponsesRequest {
    pub(super) fn from_chat_request(request: &ChatRequest) -> Result<Self, ProviderError> {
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
        let text = match &request.structured_output {
            Some(spec) => {
                spec.validate()?;
                Some(ResponsesText::from_spec(spec))
            }
            None => None,
        };
        Ok(Self {
            model: request.model.clone(),
            input,
            tools,
            stream: true,
            instructions: (!instructions.is_empty()).then(|| instructions.join("\n\n")),
            prompt_cache_key: request
                .prompt_cache
                .as_ref()
                .and_then(|plan| plan.key.clone()),
            max_output_tokens: request.max_output_tokens,
            text,
            include: vec![INCLUDE_REASONING_CIPHERTEXT],
        })
    }
}

fn push_assistant_input(message: &crate::harness::provider::ChatMessage, input: &mut Vec<Value>) {
    for block in &message.reasoning {
        input.push(reasoning_item(block));
    }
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

#[derive(Debug, serde::Serialize)]
struct ResponsesText {
    format: ResponsesTextFormat,
}

impl ResponsesText {
    fn from_spec(spec: &StructuredOutputSpec) -> Self {
        Self {
            format: ResponsesTextFormat {
                kind: JSON_SCHEMA_TYPE,
                name: spec.name.clone(),
                description: spec.description.clone(),
                schema: spec.schema.clone(),
                strict: spec.strict,
            },
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct ResponsesTextFormat {
    #[serde(rename = "type")]
    kind: &'static str,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    schema: Value,
    strict: bool,
}

fn reasoning_item(block: &ReasoningBlock) -> Value {
    let mut item = serde_json::Map::new();
    item.insert("type".to_owned(), json!(ITEM_TYPE_REASONING));
    if let Some(id) = &block.provider_item_id {
        item.insert("id".to_owned(), json!(id));
    }
    let summary = if block.kind == ReasoningKind::Text && !block.text.is_empty() {
        vec![json!({"type": SUMMARY_TEXT_TYPE, "text": block.text})]
    } else {
        Vec::new()
    };
    item.insert("summary".to_owned(), Value::Array(summary));
    if let Some(encrypted) = &block.encrypted_content {
        item.insert("encrypted_content".to_owned(), json!(encrypted));
    }
    Value::Object(item)
}

fn tool_to_value(tool: &crate::harness::provider::ToolDefinition) -> Value {
    json!({
        "type": "function",
        "name": tool.name,
        "description": tool.description,
        "parameters": tool.parameters,
    })
}
