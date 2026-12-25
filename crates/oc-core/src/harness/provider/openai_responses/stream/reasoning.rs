//! Responses reasoning item 累积、完成与加密内容透传。

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::harness::provider::{ProviderEvent, ReasoningBlock};

const SUMMARY_TEXT_TYPE: &str = "summary_text";
const REASONING_TEXT_TYPE: &str = "reasoning_text";

#[derive(Debug, Clone, Default)]
struct PendingReasoning {
    index: usize,
    item_id: Option<String>,
    text: String,
    encrypted_content: Option<String>,
    started: bool,
}

#[derive(Debug, Default)]
pub(super) struct ReasoningAccumulator {
    entries: BTreeMap<String, PendingReasoning>,
    order: Vec<String>,
    completed: BTreeSet<String>,
}

impl ReasoningAccumulator {
    /// 记录 reasoning item 开始；重复 item 不会重复发射 Started。
    pub(super) fn on_item_added(
        &mut self,
        key: &str,
        index: usize,
        item_id: Option<String>,
        output: &mut Vec<ProviderEvent>,
    ) {
        let _ = self.ensure(key, index, item_id, output);
    }

    /// 累积 reasoning 文本增量并发射带 index 的增量事件。
    pub(super) fn on_delta(
        &mut self,
        key: &str,
        fallback_index: usize,
        item_id: Option<String>,
        delta: &str,
        output: &mut Vec<ProviderEvent>,
    ) {
        let entry = self.ensure(key, fallback_index, item_id, output);
        let index = entry.index;
        entry.text.push_str(delta);
        output.push(ProviderEvent::ReasoningDelta {
            index,
            delta: delta.to_owned(),
        });
    }

    /// 使用最终 item 的 summary/content/encrypted_content 覆盖累积状态并完成。
    pub(super) fn complete_item(
        &mut self,
        key: &str,
        fallback_index: usize,
        item: &Value,
        output: &mut Vec<ProviderEvent>,
    ) {
        let summary = collect_parts(item, "summary", SUMMARY_TEXT_TYPE);
        let raw = collect_parts(item, "content", REASONING_TEXT_TYPE);
        let text = if summary.is_empty() { raw } else { summary };
        let encrypted = item
            .get("encrypted_content")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let item_id = item.get("id").and_then(Value::as_str).map(str::to_owned);
        let entry = self.ensure(key, fallback_index, item_id, output);
        if !text.is_empty() {
            entry.text = text;
        }
        if encrypted.is_some() {
            entry.encrypted_content = encrypted;
        }
        self.complete_key(key, output);
    }

    /// 流结束时补齐仍未完成的 reasoning 块。
    pub(super) fn complete_pending(&mut self, output: &mut Vec<ProviderEvent>) {
        let order = self.order.clone();
        for key in order {
            self.complete_key(&key, output);
        }
    }

    fn ensure(
        &mut self,
        key: &str,
        fallback_index: usize,
        item_id: Option<String>,
        output: &mut Vec<ProviderEvent>,
    ) -> &mut PendingReasoning {
        let entry = match self.entries.entry(key.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(vacant) => {
                self.order.push(key.to_owned());
                vacant.insert(PendingReasoning {
                    index: fallback_index,
                    item_id: item_id.clone(),
                    ..PendingReasoning::default()
                })
            }
        };
        if !entry.started {
            entry.started = true;
            output.push(ProviderEvent::ReasoningStarted {
                index: entry.index,
                item_id: entry.item_id.clone(),
            });
        }
        if entry.item_id.is_none() {
            entry.item_id = item_id;
        }
        entry
    }

    fn complete_key(&mut self, key: &str, output: &mut Vec<ProviderEvent>) {
        if self.completed.contains(key) {
            return;
        }
        let Some(entry) = self.entries.get(key).cloned() else {
            return;
        };
        if entry.text.is_empty() && entry.encrypted_content.is_none() {
            return;
        }
        let mut block = ReasoningBlock::text(entry.text);
        if let Some(encrypted) = entry.encrypted_content {
            block = block.with_encrypted_content(encrypted);
        }
        if let Some(item_id) = entry.item_id {
            block = block.with_provider_item_id(item_id);
        }
        output.push(ProviderEvent::ReasoningCompleted {
            index: entry.index,
            block,
        });
        self.completed.insert(key.to_owned());
    }
}

fn collect_parts(item: &Value, field: &str, expected_type: &str) -> String {
    let mut text = String::new();
    for part in item
        .get(field)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if part.get("type").and_then(Value::as_str) == Some(expected_type)
            && let Some(chunk) = part.get("text").and_then(Value::as_str)
        {
            text.push_str(chunk);
        }
    }
    text
}
