//! Anthropic usage 归并：缓存读取/写入与总输入 token。

use serde_json::Value;

use crate::harness::provider::TokenUsage;

/// Anthropic 分阶段上报的 usage 累加器。
#[derive(Debug, Default)]
pub(super) struct AnthropicUsage {
    uncached_input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
}

impl AnthropicUsage {
    /// 合并 `message_start.message.usage`。
    pub(super) fn update_start(&mut self, usage: Option<&Value>) {
        if let Some(input_tokens) = usage
            .and_then(|usage| usage.get("input_tokens"))
            .and_then(Value::as_u64)
        {
            self.uncached_input_tokens = input_tokens;
        }
        if let Some(cache_read) = usage.and_then(cache_read_input_tokens) {
            self.cache_read_input_tokens = cache_read;
        }
        if let Some(cache_write) = usage.and_then(cache_creation_input_tokens) {
            self.cache_creation_input_tokens = cache_write;
        }
    }

    /// 合并 `message_delta.usage`；输入总量以 message_start 为准。
    pub(super) fn update_delta(&mut self, usage: Option<&Value>) {
        if let Some(output_tokens) = usage
            .and_then(|usage| usage.get("output_tokens"))
            .and_then(Value::as_u64)
        {
            self.output_tokens = output_tokens;
        }
        if let Some(cache_read) = usage.and_then(cache_read_input_tokens) {
            self.cache_read_input_tokens = cache_read;
        }
        if let Some(cache_write) = usage.and_then(cache_creation_input_tokens) {
            self.cache_creation_input_tokens = cache_write;
        }
    }

    /// 输出统一 TokenUsage；input_tokens 为 uncached + read + write。
    pub(super) fn token_usage(&self) -> TokenUsage {
        TokenUsage {
            input_tokens: self
                .uncached_input_tokens
                .saturating_add(self.cache_read_input_tokens)
                .saturating_add(self.cache_creation_input_tokens),
            output_tokens: self.output_tokens,
            cache_read_tokens: self.cache_read_input_tokens,
            cache_write_tokens: self.cache_creation_input_tokens,
        }
    }
}

fn cache_read_input_tokens(usage: &Value) -> Option<u64> {
    usage.get("cache_read_input_tokens").and_then(Value::as_u64)
}

fn cache_creation_input_tokens(usage: &Value) -> Option<u64> {
    if let Some(tokens) = usage
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
    {
        return Some(tokens);
    }
    let creation = usage.get("cache_creation")?;
    let five_minutes = creation
        .get("ephemeral_5m_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let one_hour = creation
        .get("ephemeral_1h_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Some(five_minutes.saturating_add(one_hour))
}
