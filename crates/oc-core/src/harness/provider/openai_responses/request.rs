//! OpenAI Responses 请求体 DTO 与映射。

use serde_json::{Value, json};

use crate::harness::provider::{
    ChatContentPart, ChatMessage, ChatRequest, ChatRole, ImageDetail, ProviderError,
    ReasoningBlock, ReasoningKind, StructuredOutputSpec,
};

use super::ITEM_TYPE_FUNCTION_CALL;

const ITEM_TYPE_REASONING: &str = "reasoning";
const SUMMARY_TEXT_TYPE: &str = "summary_text";
const INPUT_TEXT_TYPE: &str = "input_text";
const INPUT_IMAGE_TYPE: &str = "input_image";
const INPUT_FILE_TYPE: &str = "input_file";
const OUTPUT_TEXT_TYPE: &str = "output_text";
const INCLUDE_REASONING_CIPHERTEXT: &str = "reasoning.encrypted_content";
const JSON_SCHEMA_TYPE: &str = "json_schema";
const WEB_SEARCH_TOOL_TYPE: &str = "web_search";
const INCLUDE_WEB_SEARCH_RESULTS: &str = "web_search_call.results";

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
    prompt_cache_retention: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ResponsesReasoning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<ResponsesText>,
    include: Vec<&'static str>,
}

impl ResponsesRequest {
    pub(super) fn from_chat_request(
        request: &ChatRequest,
        native_web_search: bool,
        cache_retention: Option<&str>,
    ) -> Result<Self, ProviderError> {
        let mut instructions = Vec::new();
        let mut input = Vec::new();
        for message in &request.messages {
            match message.role {
                ChatRole::System => {
                    instructions.push(message.text_lossy());
                }
                ChatRole::User => input.push(json!({
                    "role": "user",
                    "content": responses_user_content(message)?,
                })),
                ChatRole::Assistant => {
                    push_assistant_input(message, &mut input);
                }
                ChatRole::Tool => {
                    let text_only = message
                        .content
                        .iter()
                        .all(|part| matches!(part, ChatContentPart::Text { .. }));
                    let output = if text_only {
                        json!(message.text_lossy())
                    } else {
                        Value::Array(responses_user_content(message)?)
                    };
                    input.push(json!({
                        "type": "function_call_output",
                        "call_id": message.tool_call_id.clone().unwrap_or_default(),
                        "output": output,
                    }));
                }
            }
        }
        let mut tools: Vec<Value> = request.tools.iter().map(tool_to_value).collect();
        if native_web_search {
            tools.push(json!({"type": WEB_SEARCH_TOOL_TYPE}));
        }
        let mut include = vec![INCLUDE_REASONING_CIPHERTEXT];
        if native_web_search {
            include.push(INCLUDE_WEB_SEARCH_RESULTS);
        }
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
            prompt_cache_retention: request
                .prompt_cache
                .as_ref()
                .and(cache_retention)
                .map(str::to_owned),
            max_output_tokens: request.max_output_tokens,
            reasoning: request
                .reasoning_effort
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|effort| ResponsesReasoning {
                    effort: effort.to_owned(),
                }),
            text,
            include,
        })
    }
}

/// Responses API 的 `reasoning` 对象（`{ "effort": "high" }`）。
#[derive(Debug, serde::Serialize)]
struct ResponsesReasoning {
    effort: String,
}

fn responses_user_content(message: &ChatMessage) -> Result<Vec<Value>, ProviderError> {
    let mut content = Vec::with_capacity(message.content.len());
    for part in &message.content {
        match part {
            ChatContentPart::Text { text } => {
                content.push(json!({"type": INPUT_TEXT_TYPE, "text": text}));
            }
            ChatContentPart::Image { url, detail } => {
                let mut block = serde_json::Map::new();
                block.insert("type".to_owned(), json!(INPUT_IMAGE_TYPE));
                block.insert("image_url".to_owned(), json!(url));
                if let Some(detail) = detail {
                    block.insert("detail".to_owned(), json!(image_detail_label(*detail)));
                }
                content.push(Value::Object(block));
            }
            ChatContentPart::File {
                name,
                mime_type,
                data_base64,
            } => {
                content.push(json!({
                    "type": INPUT_FILE_TYPE,
                    "filename": name.clone().unwrap_or_else(|| "attachment".to_owned()),
                    "file_data": format!("data:{mime_type};base64,{data_base64}"),
                }));
            }
        }
    }
    if content.is_empty() {
        content.push(json!({"type": INPUT_TEXT_TYPE, "text": ""}));
    }
    Ok(content)
}

fn image_detail_label(detail: ImageDetail) -> &'static str {
    match detail {
        ImageDetail::Auto => "auto",
        ImageDetail::Low => "low",
        ImageDetail::High => "high",
    }
}

fn push_assistant_input(message: &ChatMessage, input: &mut Vec<Value>) {
    for block in &message.reasoning {
        input.push(reasoning_item(block));
    }
    let text = message.text_lossy();
    if !text.is_empty() && !message.has_image() && !message.has_file() {
        input.push(json!({
            "role": "assistant",
            "content": [{"type": OUTPUT_TEXT_TYPE, "text": text}],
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
