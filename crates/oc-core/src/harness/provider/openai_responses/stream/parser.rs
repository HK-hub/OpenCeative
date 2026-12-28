//! Responses 流状态机：跟踪工具调用项、reasoning 项与完成状态。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::harness::provider::{ProviderError, ProviderEvent, ProviderToolCall, TokenUsage};

use super::super::ITEM_TYPE_FUNCTION_CALL;
use super::reasoning::ReasoningAccumulator;

const ITEM_TYPE_REASONING: &str = "reasoning";

#[derive(Debug, Clone, Default)]
struct PendingCall {
    index: usize,
    call_id: String,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
pub(crate) struct ResponsesParser {
    calls: BTreeMap<String, PendingCall>,
    pub(super) order: Vec<String>,
    completed: BTreeSet<String>,
    next_index: usize,
    pub(super) saw_payload: bool,
    completion_emitted: bool,
    reasoning: ReasoningAccumulator,
}

impl ResponsesParser {
    fn item_key(value: &Value) -> Option<String> {
        value
            .get("item_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                value
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|index| format!("index:{index}"))
            })
    }

    fn item_key_from_item(value: &Value, item: &Value) -> String {
        item.get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                value
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|index| format!("index:{index}"))
            })
            .unwrap_or_else(|| item.to_string())
    }

    pub(super) fn complete_call(
        &mut self,
        key: &str,
        output: &mut Vec<ProviderEvent>,
    ) -> Result<(), ProviderError> {
        let Some(call) = self.calls.get(key).cloned() else {
            return Ok(());
        };
        if self.completed.contains(key) {
            return Ok(());
        }
        if call.name.trim().is_empty() {
            return Err(ProviderError::Protocol(
                "OpenAI Responses 工具调用缺少名称".to_owned(),
            ));
        }
        self.completed.insert(key.to_owned());
        output.push(ProviderEvent::ToolCallCompleted {
            index: call.index,
            call: ProviderToolCall {
                id: call.call_id,
                name: call.name,
                arguments: call.arguments,
            },
        });
        Ok(())
    }

    pub(super) fn emit_completed(
        &mut self,
        reason: Option<String>,
        output: &mut Vec<ProviderEvent>,
    ) {
        if !self.completion_emitted {
            output.push(ProviderEvent::ResponseCompleted {
                finish_reason: reason,
            });
            self.completion_emitted = true;
        }
    }

    pub(super) fn on_output_item_added(&mut self, value: &Value, output: &mut Vec<ProviderEvent>) {
        let item = value.get("item").cloned().unwrap_or(Value::Null);
        let item_type = item.get("type").and_then(Value::as_str);
        if item_type == Some(ITEM_TYPE_REASONING) {
            let key = Self::item_key_from_item(value, &item);
            let index = self.output_index(value);
            let item_id = item.get("id").and_then(Value::as_str).map(str::to_owned);
            self.reasoning.on_item_added(&key, index, item_id, output);
            return;
        }
        if item_type != Some(ITEM_TYPE_FUNCTION_CALL) {
            return;
        }
        let key = Self::item_key_from_item(value, &item);
        let index = self.output_index(value);
        let call_id = item
            .get("call_id")
            .and_then(Value::as_str)
            .or_else(|| item.get("id").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let arguments = item
            .get("arguments")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if !self.calls.contains_key(&key) {
            self.calls.insert(
                key.clone(),
                PendingCall {
                    index,
                    call_id: call_id.clone(),
                    name: name.clone(),
                    arguments,
                },
            );
            self.order.push(key);
        }
        output.push(ProviderEvent::ToolCallStarted {
            index,
            id: call_id,
            name,
        });
    }

    pub(super) fn on_reasoning_delta(&mut self, value: &Value, output: &mut Vec<ProviderEvent>) {
        let Some(delta) = value.get("delta").and_then(Value::as_str) else {
            return;
        };
        let fallback_index = value
            .get("output_index")
            .and_then(Value::as_u64)
            .map(|index| index as usize)
            .unwrap_or_else(|| self.output_index(value));
        let item_id = value
            .get("item_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let key = Self::item_key(value).unwrap_or_else(|| format!("index:{fallback_index}"));
        self.reasoning
            .on_delta(&key, fallback_index, item_id, delta, output);
    }

    pub(super) fn on_arguments_delta(&mut self, value: &Value, output: &mut Vec<ProviderEvent>) {
        let Some(key) = Self::item_key(value) else {
            return;
        };
        let Some(delta) = value.get("delta").and_then(Value::as_str) else {
            return;
        };
        if let Some(call) = self.calls.get_mut(&key) {
            call.arguments.push_str(delta);
            output.push(ProviderEvent::ToolCallDelta {
                index: call.index,
                arguments_delta: delta.to_owned(),
            });
        }
    }

    pub(super) fn on_arguments_done(&mut self, value: &Value) {
        if let Some(key) = Self::item_key(value)
            && let Some(arguments) = value.get("arguments").and_then(Value::as_str)
            && let Some(call) = self.calls.get_mut(&key)
            && call.arguments.is_empty()
        {
            call.arguments = arguments.to_owned();
        }
    }

    pub(super) fn on_output_item_done(
        &mut self,
        value: &Value,
        output: &mut Vec<ProviderEvent>,
    ) -> Result<(), ProviderError> {
        let item = value.get("item").cloned().unwrap_or(Value::Null);
        if item.get("type").and_then(Value::as_str) == Some(ITEM_TYPE_REASONING) {
            let index = self.output_index(value);
            let key = item
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("index:{index}"));
            self.reasoning.complete_item(&key, index, &item, output);
            return Ok(());
        }
        if item.get("type").and_then(Value::as_str) != Some(ITEM_TYPE_FUNCTION_CALL) {
            return Ok(());
        }
        let key = Self::item_key_from_item(value, &item);
        let final_arguments = item
            .get("arguments")
            .and_then(Value::as_str)
            .filter(|arguments| !arguments.is_empty())
            .map(str::to_owned);
        self.ensure_pending_call(&key, &item, final_arguments);
        self.complete_call(&key, output)
    }

    pub(super) fn on_response_completed(&mut self, value: &Value, output: &mut Vec<ProviderEvent>) {
        let response = value.get("response");
        if let Some(items) = response
            .and_then(|response| response.get("output"))
            .and_then(Value::as_array)
        {
            for (index, item) in items.iter().enumerate() {
                if item.get("type").and_then(Value::as_str) == Some(ITEM_TYPE_REASONING) {
                    let key = item
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("index:{index}"));
                    self.reasoning.complete_item(&key, index, item, output);
                }
            }
        }
        if let Some(usage) = response.and_then(|response| response.get("usage")) {
            let details = usage.get("input_tokens_details");
            let cache_read_tokens = details
                .and_then(|details| details.get("cached_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cache_write_tokens = details
                .and_then(|details| details.get("cache_write_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            output.push(ProviderEvent::UsageReported {
                usage: TokenUsage {
                    input_tokens: usage
                        .get("input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    output_tokens: usage
                        .get("output_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    cache_read_tokens,
                    cache_write_tokens,
                },
            });
        }
        self.emit_completed(None, output);
    }

    pub(super) fn complete_pending_reasoning(&mut self, output: &mut Vec<ProviderEvent>) {
        self.reasoning.complete_pending(output);
    }

    fn output_index(&mut self, value: &Value) -> usize {
        value
            .get("output_index")
            .and_then(Value::as_u64)
            .map(|index| index as usize)
            .unwrap_or_else(|| {
                let index = self.next_index;
                self.next_index += 1;
                index
            })
    }

    fn ensure_pending_call(&mut self, key: &str, item: &Value, final_arguments: Option<String>) {
        if let Some(call) = self.calls.get_mut(key) {
            if let Some(arguments) = final_arguments {
                call.arguments = arguments;
            }
            return;
        }
        let index = self.next_index;
        self.next_index += 1;
        self.order.push(key.to_owned());
        self.calls.insert(
            key.to_owned(),
            PendingCall {
                index,
                call_id: item
                    .get("call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                name: item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                arguments: final_arguments.unwrap_or_default(),
            },
        );
    }
}
