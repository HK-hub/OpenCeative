//! Responses SSE 事件到统一 ProviderEvent 的解码。

use serde_json::Value;

use crate::harness::provider::sse::{SseEvent, SseParser};
use crate::harness::provider::{ProviderError, ProviderEvent};

use super::parser::ResponsesParser;

const EVENT_RESPONSE_CREATED: &str = "response.created";
const EVENT_OUTPUT_TEXT_DELTA: &str = "response.output_text.delta";
const EVENT_REASONING_SUMMARY_DELTA: &str = "response.reasoning_summary_text.delta";
const EVENT_REASONING_TEXT_DELTA: &str = "response.reasoning_text.delta";
const EVENT_OUTPUT_ITEM_ADDED: &str = "response.output_item.added";
const EVENT_OUTPUT_ITEM_DONE: &str = "response.output_item.done";
const EVENT_FUNCTION_ARGUMENTS_DELTA: &str = "response.function_call_arguments.delta";
const EVENT_FUNCTION_ARGUMENTS_DONE: &str = "response.function_call_arguments.done";
const EVENT_RESPONSE_COMPLETED: &str = "response.completed";
const EVENT_RESPONSE_INCOMPLETE: &str = "response.incomplete";
const EVENT_RESPONSE_FAILED: &str = "response.failed";
const EVENT_ERROR: &str = "error";

impl SseParser for ResponsesParser {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError> {
        let value: Value = serde_json::from_str(&event.data).map_err(|error| {
            ProviderError::Protocol(format!("OpenAI Responses 事件解析失败：{error}"))
        })?;
        self.saw_payload = true;
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut output = Vec::new();
        match event_type {
            EVENT_RESPONSE_CREATED => {}
            EVENT_OUTPUT_TEXT_DELTA => push_text_delta(&value, &mut output),
            EVENT_REASONING_SUMMARY_DELTA | EVENT_REASONING_TEXT_DELTA => {
                push_reasoning_delta(&value, &mut output);
            }
            EVENT_OUTPUT_ITEM_ADDED => self.on_output_item_added(&value, &mut output),
            EVENT_FUNCTION_ARGUMENTS_DELTA => self.on_arguments_delta(&value, &mut output),
            EVENT_FUNCTION_ARGUMENTS_DONE => self.on_arguments_done(&value),
            EVENT_OUTPUT_ITEM_DONE => self.on_output_item_done(&value, &mut output)?,
            EVENT_RESPONSE_COMPLETED => self.on_response_completed(&value, &mut output),
            EVENT_RESPONSE_INCOMPLETE => {
                self.emit_completed(Some("incomplete".to_owned()), &mut output);
            }
            EVENT_RESPONSE_FAILED => return Err(response_failed_error(&value)),
            EVENT_ERROR => return Err(response_error(&value)),
            _ => {}
        }
        Ok(output)
    }

    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        if !self.saw_payload {
            return Err(ProviderError::Protocol(
                "OpenAI Responses 流为空".to_owned(),
            ));
        }
        let mut output = Vec::new();
        for key in self.order.clone() {
            self.complete_call(&key, &mut output)?;
        }
        self.emit_completed(None, &mut output);
        Ok(output)
    }
}

fn push_text_delta(value: &Value, output: &mut Vec<ProviderEvent>) {
    if let Some(delta) = value.get("delta").and_then(Value::as_str)
        && !delta.is_empty()
    {
        output.push(ProviderEvent::TextDelta(delta.to_owned()));
    }
}

fn push_reasoning_delta(value: &Value, output: &mut Vec<ProviderEvent>) {
    if let Some(delta) = value.get("delta").and_then(Value::as_str)
        && !delta.is_empty()
    {
        output.push(ProviderEvent::ReasoningDelta(delta.to_owned()));
    }
}

fn response_failed_error(value: &Value) -> ProviderError {
    let message = value
        .get("response")
        .and_then(|response| response.get("error"))
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("Responses 请求失败");
    ProviderError::Protocol(format!("OpenAI Responses 失败：{message}"))
}

fn response_error(value: &Value) -> ProviderError {
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("未知错误");
    ProviderError::Protocol(format!("OpenAI Responses 错误：{message}"))
}
