//! OpenAI Chat Completions SSE 事件 DTO 与解析器。

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::harness::provider::sse::{SseEvent, SseParser};
use crate::harness::provider::{
    ProviderError, ProviderEvent, ProviderToolCall, ReasoningBlock, TokenUsage,
};

const OPENAI_SSE_DONE: &str = "[DONE]";
const GENERATED_TOOL_CALL_ID_PREFIX: &str = "call_generated_";

#[derive(Debug, Deserialize)]
struct OpenAiStreamChunk {
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
    #[serde(default)]
    usage: Option<OpenAiUsage>,
}

#[derive(Debug, Deserialize)]
struct OpenAiChoice {
    #[serde(default)]
    delta: OpenAiDelta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct OpenAiDelta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<OpenAiDeltaToolCall>>,
}

#[derive(Debug, Deserialize)]
struct OpenAiDeltaToolCall {
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<OpenAiDeltaFunction>,
}

#[derive(Debug, Default, Deserialize)]
struct OpenAiDeltaFunction {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAiUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
    #[serde(default)]
    prompt_tokens_details: Option<OpenAiPromptTokensDetails>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct OpenAiPromptTokensDetails {
    #[serde(default)]
    cached_tokens: Option<u64>,
}

#[derive(Debug, Default)]
struct PartialToolCall {
    id: Option<String>,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
pub(crate) struct OpenAiChatParser {
    tool_calls: BTreeMap<usize, PartialToolCall>,
    started: BTreeSet<usize>,
    usage: TokenUsage,
    finish_reason: Option<String>,
    saw_payload: bool,
    reasoning: String,
    reasoning_started: bool,
}

impl OpenAiChatParser {
    fn generated_id(index: usize) -> String {
        format!("{GENERATED_TOOL_CALL_ID_PREFIX}{index}")
    }

    fn apply_tool_call(&mut self, call: OpenAiDeltaToolCall, output: &mut Vec<ProviderEvent>) {
        let partial = self.tool_calls.entry(call.index).or_default();
        if let Some(id) = call.id
            && partial.id.is_none()
        {
            partial.id = Some(id);
        }
        let mut arguments_delta = String::new();
        if let Some(function) = call.function {
            if let Some(name) = function.name {
                partial.name.push_str(&name);
            }
            if let Some(arguments) = function.arguments {
                partial.arguments.push_str(&arguments);
                arguments_delta = arguments;
            }
        }
        if self.started.insert(call.index) {
            output.push(ProviderEvent::ToolCallStarted {
                index: call.index,
                id: partial
                    .id
                    .clone()
                    .unwrap_or_else(|| Self::generated_id(call.index)),
                name: partial.name.clone(),
            });
        }
        if !arguments_delta.is_empty() {
            output.push(ProviderEvent::ToolCallDelta {
                index: call.index,
                arguments_delta,
            });
        }
    }

    fn apply_reasoning(&mut self, delta: String, output: &mut Vec<ProviderEvent>) {
        if delta.is_empty() {
            return;
        }
        if !self.reasoning_started {
            self.reasoning_started = true;
            output.push(ProviderEvent::ReasoningStarted {
                index: 0,
                item_id: None,
            });
        }
        self.reasoning.push_str(&delta);
        output.push(ProviderEvent::ReasoningDelta { index: 0, delta });
    }
}

impl SseParser for OpenAiChatParser {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError> {
        if event.data.trim() == OPENAI_SSE_DONE {
            return Ok(Vec::new());
        }
        self.saw_payload = true;
        let chunk: OpenAiStreamChunk = serde_json::from_str(&event.data).map_err(|error| {
            ProviderError::Protocol(format!("OpenAI SSE 事件解析失败：{error}"))
        })?;
        let mut output = Vec::new();
        if let Some(usage) = chunk.usage {
            self.usage = TokenUsage {
                input_tokens: usage.prompt_tokens,
                output_tokens: usage.completion_tokens,
                cache_read_tokens: usage
                    .prompt_tokens_details
                    .and_then(|details| details.cached_tokens)
                    .or(usage.cache_read_input_tokens)
                    .unwrap_or(0),
                cache_write_tokens: usage.cache_creation_input_tokens.unwrap_or(0),
            };
            output.push(ProviderEvent::UsageReported { usage: self.usage });
        }
        for choice in chunk.choices {
            if let Some(content) = choice.delta.content
                && !content.is_empty()
            {
                output.push(ProviderEvent::TextDelta { delta: content });
            }
            if let Some(reasoning) = choice
                .delta
                .reasoning_content
                .filter(|value| !value.is_empty())
                .or_else(|| choice.delta.reasoning.filter(|value| !value.is_empty()))
            {
                self.apply_reasoning(reasoning, &mut output);
            }
            for call in choice.delta.tool_calls.unwrap_or_default() {
                self.apply_tool_call(call, &mut output);
            }
            if let Some(reason) = choice.finish_reason {
                self.finish_reason = Some(reason);
            }
        }
        Ok(output)
    }

    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        if !self.saw_payload {
            return Err(ProviderError::Protocol("OpenAI 流为空".to_owned()));
        }
        let mut output = Vec::new();
        for (index, partial) in std::mem::take(&mut self.tool_calls) {
            if partial.name.trim().is_empty() {
                return Err(ProviderError::Protocol(format!(
                    "OpenAI 工具调用缺少名称（index={index}）"
                )));
            }
            let call = ProviderToolCall {
                id: partial.id.unwrap_or_else(|| Self::generated_id(index)),
                name: partial.name,
                arguments: partial.arguments,
            };
            output.push(ProviderEvent::ToolCallCompleted { index, call });
        }
        if !self.reasoning.is_empty() {
            output.push(ProviderEvent::ReasoningCompleted {
                index: 0,
                block: ReasoningBlock::text(std::mem::take(&mut self.reasoning)),
            });
        }
        output.push(ProviderEvent::ResponseCompleted {
            finish_reason: self.finish_reason.take(),
        });
        Ok(output)
    }
}
