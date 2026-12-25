//! Anthropic Messages SSE 事件解析器。

use std::collections::BTreeMap;

use serde_json::Value;

use crate::harness::provider::sse::{SseEvent, SseParser};
use crate::harness::provider::{ProviderError, ProviderEvent, ProviderToolCall, TokenUsage};

const BLOCK_TYPE_TEXT: &str = "text";
const BLOCK_TYPE_TOOL_USE: &str = "tool_use";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Thinking,
    ToolUse,
}

#[derive(Debug)]
struct PendingBlock {
    kind: BlockKind,
    id: String,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
pub(crate) struct AnthropicParser {
    blocks: BTreeMap<usize, PendingBlock>,
    input_tokens: u64,
    output_tokens: u64,
    stop_reason: Option<String>,
    usage_reported: bool,
    saw_payload: bool,
    completed: bool,
}

impl AnthropicParser {
    fn usage(&self) -> TokenUsage {
        TokenUsage {
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
        }
    }

    fn report_usage_if_needed(&mut self, output: &mut Vec<ProviderEvent>) {
        if !self.usage_reported {
            output.push(ProviderEvent::UsageReported(self.usage()));
            self.usage_reported = true;
        }
    }

    fn emit_completed(&mut self, output: &mut Vec<ProviderEvent>) {
        if !self.completed {
            output.push(ProviderEvent::ResponseCompleted {
                finish_reason: self.stop_reason.take(),
            });
            self.completed = true;
        }
    }

    fn complete_tool_block(
        index: usize,
        block: PendingBlock,
    ) -> Result<ProviderEvent, ProviderError> {
        if block.kind != BlockKind::ToolUse {
            return Ok(ProviderEvent::ResponseCompleted {
                finish_reason: None,
            });
        }
        if block.name.trim().is_empty() {
            return Err(ProviderError::Protocol(format!(
                "Anthropic 工具调用缺少名称（index={index}）"
            )));
        }
        let arguments = if block.arguments.trim().is_empty() {
            "{}".to_owned()
        } else {
            block.arguments
        };
        Ok(ProviderEvent::ToolCallCompleted {
            index,
            call: ProviderToolCall {
                id: block.id,
                name: block.name,
                arguments,
            },
        })
    }

    fn on_message_start(&mut self, value: &Value) {
        if let Some(input_tokens) = value
            .get("message")
            .and_then(|message| message.get("usage"))
            .and_then(|usage| usage.get("input_tokens"))
            .and_then(Value::as_u64)
        {
            self.input_tokens = input_tokens;
        }
    }

    fn on_content_block_start(&mut self, value: &Value, output: &mut Vec<ProviderEvent>) {
        let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let block = value.get("content_block").cloned().unwrap_or(Value::Null);
        let block_type = block
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(BLOCK_TYPE_TEXT);
        match block_type {
            BLOCK_TYPE_TOOL_USE => {
                let id = block
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                self.blocks.insert(
                    index,
                    PendingBlock {
                        kind: BlockKind::ToolUse,
                        id: id.clone(),
                        name: name.clone(),
                        arguments: String::new(),
                    },
                );
                output.push(ProviderEvent::ToolCallStarted { index, id, name });
            }
            "thinking" => {
                self.insert_empty_block(index, BlockKind::Thinking);
            }
            _ => self.insert_empty_block(index, BlockKind::Text),
        }
    }

    fn insert_empty_block(&mut self, index: usize, kind: BlockKind) {
        self.blocks.insert(
            index,
            PendingBlock {
                kind,
                id: String::new(),
                name: String::new(),
                arguments: String::new(),
            },
        );
    }

    fn on_content_block_delta(&mut self, value: &Value, output: &mut Vec<ProviderEvent>) {
        let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let delta = value.get("delta").cloned().unwrap_or(Value::Null);
        match delta
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "text_delta" => push_non_empty(
                delta.get("text").and_then(Value::as_str),
                |text| ProviderEvent::TextDelta(text.to_owned()),
                output,
            ),
            "thinking_delta" => push_non_empty(
                delta.get("thinking").and_then(Value::as_str),
                |thinking| ProviderEvent::ReasoningDelta(thinking.to_owned()),
                output,
            ),
            "input_json_delta" => {
                if let Some(partial) = delta.get("partial_json").and_then(Value::as_str)
                    && let Some(block) = self.blocks.get_mut(&index)
                    && block.kind == BlockKind::ToolUse
                {
                    block.arguments.push_str(partial);
                    output.push(ProviderEvent::ToolCallDelta {
                        index,
                        arguments_delta: partial.to_owned(),
                    });
                }
            }
            _ => {}
        }
    }

    fn on_content_block_stop(
        &mut self,
        value: &Value,
        output: &mut Vec<ProviderEvent>,
    ) -> Result<(), ProviderError> {
        let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        if let Some(block) = self.blocks.remove(&index)
            && block.kind == BlockKind::ToolUse
        {
            output.push(Self::complete_tool_block(index, block)?);
        }
        Ok(())
    }

    fn on_message_delta(&mut self, value: &Value, output: &mut Vec<ProviderEvent>) {
        if let Some(stop_reason) = value
            .get("delta")
            .and_then(|delta| delta.get("stop_reason"))
            .and_then(Value::as_str)
        {
            self.stop_reason = Some(stop_reason.to_owned());
        }
        if let Some(output_tokens) = value
            .get("usage")
            .and_then(|usage| usage.get("output_tokens"))
            .and_then(Value::as_u64)
        {
            self.output_tokens = output_tokens;
        }
        self.report_usage_if_needed(output);
    }
}

impl SseParser for AnthropicParser {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError> {
        let value: Value = serde_json::from_str(&event.data)
            .map_err(|error| ProviderError::Protocol(format!("Anthropic 事件解析失败：{error}")))?;
        self.saw_payload = true;
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .or(event.event.as_deref())
            .unwrap_or_default();
        let mut output = Vec::new();
        match event_type {
            "message_start" => self.on_message_start(&value),
            "content_block_start" => self.on_content_block_start(&value, &mut output),
            "content_block_delta" => self.on_content_block_delta(&value, &mut output),
            "content_block_stop" => self.on_content_block_stop(&value, &mut output)?,
            "message_delta" => self.on_message_delta(&value, &mut output),
            "message_stop" => {
                self.report_usage_if_needed(&mut output);
                self.emit_completed(&mut output);
            }
            "error" => return Err(stream_error(&value)),
            "ping" => {}
            _ => {}
        }
        Ok(output)
    }

    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        if !self.saw_payload {
            return Err(ProviderError::Protocol("Anthropic 流为空".to_owned()));
        }
        let mut output = Vec::new();
        for (index, block) in std::mem::take(&mut self.blocks) {
            if block.kind == BlockKind::ToolUse {
                output.push(Self::complete_tool_block(index, block)?);
            }
        }
        self.report_usage_if_needed(&mut output);
        self.emit_completed(&mut output);
        Ok(output)
    }
}

fn push_non_empty(
    text: Option<&str>,
    map: impl FnOnce(&str) -> ProviderEvent,
    output: &mut Vec<ProviderEvent>,
) {
    if let Some(text) = text
        && !text.is_empty()
    {
        output.push(map(text));
    }
}

fn stream_error(value: &Value) -> ProviderError {
    let message = value
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("未知错误");
    ProviderError::Protocol(format!("Anthropic 流错误：{message}"))
}
