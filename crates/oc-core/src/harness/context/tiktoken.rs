//! 基于 `tiktoken-rs` 的 Token 估算器。
//!
//! 复用参考 Agent（Goose 等）采用的 `o200k_base` 编码，按消息/工具声明
//! 结构追加固定开销，并使用有界 LRU 缓存避免重复编码长上下文。

use std::num::NonZeroUsize;
use std::sync::Mutex;

use lru::LruCache;
use oc_protocol::MessageNode;
use tiktoken_rs::o200k_base_singleton;

use crate::harness::provider::ToolDefinition;

use super::ports::TokenEstimator;

const TOKEN_CACHE_CAPACITY: usize = 1_024;
const MAX_CACHED_TEXT_BYTES: usize = 4_096;
const MESSAGE_OVERHEAD_TOKENS: u64 = 4;
const TOOL_OVERHEAD_TOKENS: u64 = 8;
const IMAGE_ATTACHMENT_TOKENS: u64 = 85;
const FILE_ATTACHMENT_TOKENS: u64 = 256;

/// 使用 `o200k_base` 词表的 Token 估算器。
pub struct TiktokenTokenEstimator {
    cache: Mutex<LruCache<String, u64>>,
    message_overhead_tokens: u64,
    tool_overhead_tokens: u64,
}

impl Default for TiktokenTokenEstimator {
    fn default() -> Self {
        let capacity = NonZeroUsize::new(TOKEN_CACHE_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        Self {
            cache: Mutex::new(LruCache::new(capacity)),
            message_overhead_tokens: MESSAGE_OVERHEAD_TOKENS,
            tool_overhead_tokens: TOOL_OVERHEAD_TOKENS,
        }
    }
}

impl TiktokenTokenEstimator {
    /// 创建使用默认 `o200k_base` 词表与有界缓存的估算器。
    pub fn new() -> Self {
        Self::default()
    }

    fn count_tokens(&self, text: &str) -> u64 {
        if text.is_empty() {
            return 0;
        }
        let cacheable = text.len() <= MAX_CACHED_TEXT_BYTES;
        if cacheable && let Some(cached) = self.lock_cache().get(text).copied() {
            return cached;
        }
        let encoded = o200k_base_singleton().encode_with_special_tokens(text);
        let tokens = u64::try_from(encoded.len()).unwrap_or(u64::MAX);
        if cacheable {
            self.lock_cache().put(text.to_owned(), tokens);
        }
        tokens
    }

    fn lock_cache(&self) -> std::sync::MutexGuard<'_, LruCache<String, u64>> {
        self.cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl TokenEstimator for TiktokenTokenEstimator {
    fn estimate_text(&self, text: &str) -> u64 {
        self.count_tokens(text)
    }

    fn estimate_message(&self, message: &MessageNode) -> u64 {
        let mut tokens = self
            .count_tokens(&message.content)
            .saturating_add(self.message_overhead_tokens);
        for attachment in &message.attachments {
            tokens = tokens.saturating_add(match attachment.kind {
                oc_protocol::MessageAttachmentKind::Image => IMAGE_ATTACHMENT_TOKENS,
                oc_protocol::MessageAttachmentKind::File => FILE_ATTACHMENT_TOKENS,
            });
        }
        for call in &message.tool_calls {
            tokens = tokens
                .saturating_add(self.count_tokens(&call.id))
                .saturating_add(self.count_tokens(&call.name))
                .saturating_add(self.count_tokens(&call.arguments));
        }
        for block in &message.reasoning {
            tokens = tokens
                .saturating_add(self.count_tokens(&block.text))
                .saturating_add(
                    block
                        .signature
                        .as_deref()
                        .map_or(0, |value| self.count_tokens(value)),
                )
                .saturating_add(
                    block
                        .encrypted_content
                        .as_deref()
                        .map_or(0, |value| self.count_tokens(value)),
                );
        }
        tokens
    }

    fn estimate_tools(&self, tools: &[ToolDefinition]) -> u64 {
        tools
            .iter()
            .map(|tool| {
                let encoded = serde_json::to_string(tool).unwrap_or_default();
                self.count_tokens(&encoded)
                    .saturating_add(self.tool_overhead_tokens)
            })
            .sum()
    }
}
