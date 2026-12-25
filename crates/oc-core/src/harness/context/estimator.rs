//! 保守近似 Token 估算器；中英文混合场景按固定字符/token 换算。

use oc_protocol::MessageNode;

use crate::harness::provider::ToolDefinition;

use super::ports::TokenEstimator;

const DEFAULT_CHARS_PER_TOKEN: u64 = 2;
const DEFAULT_MESSAGE_OVERHEAD_TOKENS: u64 = 4;

/// 保守的近似 token 估算器；中英文混合场景按固定字符/token 换算。
#[derive(Debug, Clone, Copy)]
pub struct ApproxTokenEstimator {
    chars_per_token: u64,
    message_overhead_tokens: u64,
}

impl Default for ApproxTokenEstimator {
    fn default() -> Self {
        Self {
            chars_per_token: DEFAULT_CHARS_PER_TOKEN,
            message_overhead_tokens: DEFAULT_MESSAGE_OVERHEAD_TOKENS,
        }
    }
}

impl ApproxTokenEstimator {
    /// 使用自定义字符/token 比例创建估算器。
    pub fn with_chars_per_token(chars_per_token: u64) -> Self {
        Self {
            chars_per_token: chars_per_token.max(1),
            ..Self::default()
        }
    }
}

impl TokenEstimator for ApproxTokenEstimator {
    fn estimate_text(&self, text: &str) -> u64 {
        let chars = u64::try_from(text.chars().count()).unwrap_or(u64::MAX);
        chars.div_ceil(self.chars_per_token)
    }

    fn estimate_message(&self, message: &MessageNode) -> u64 {
        let mut tokens = self
            .estimate_text(&message.content)
            .saturating_add(self.message_overhead_tokens);
        for call in &message.tool_calls {
            tokens = tokens
                .saturating_add(self.estimate_text(&call.id))
                .saturating_add(self.estimate_text(&call.name))
                .saturating_add(self.estimate_text(&call.arguments));
        }
        tokens
    }

    fn estimate_tools(&self, tools: &[ToolDefinition]) -> u64 {
        tools
            .iter()
            .map(|tool| {
                let encoded = serde_json::to_string(tool).unwrap_or_default();
                self.estimate_text(&encoded)
            })
            .sum()
    }
}
