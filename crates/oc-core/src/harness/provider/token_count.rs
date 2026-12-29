//! 基于成熟 `tiktoken-rs` 的输入 token 计数适配器。

use std::num::NonZeroUsize;
use std::sync::Mutex;

use lru::LruCache;
use tiktoken_rs::o200k_base_singleton;

use super::metering::{TokenCount, TokenCountSource};
use super::types::{ChatContentPart, ChatRequest};

const TOKEN_CACHE_CAPACITY: usize = 1_024;
const MAX_CACHED_TEXT_BYTES: usize = 4_096;
const MESSAGE_OVERHEAD_TOKENS: u64 = 4;
const TOOL_OVERHEAD_TOKENS: u64 = 8;
const REPLY_PRIMER_TOKENS: u64 = 3;
/// 图片内容块按固定视觉 token 估算，避免把 base64 当作文本计数。
const IMAGE_TOKEN_ESTIMATE: u64 = 85;
/// 文件内容块只计元数据，不展开 base64。
const FILE_TOKEN_ESTIMATE: u64 = 256;

/// 使用 `o200k_base` 的输入计数器；只做请求投影与缓存，不实现分词算法。
#[derive(Debug)]
pub(crate) struct TiktokenInputCounter {
    cache: Mutex<LruCache<String, u64>>,
}

impl Default for TiktokenInputCounter {
    fn default() -> Self {
        let capacity = NonZeroUsize::new(TOKEN_CACHE_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        Self {
            cache: Mutex::new(LruCache::new(capacity)),
        }
    }
}

impl TiktokenInputCounter {
    /// 统计统一聊天请求的输入 token。
    pub(crate) fn count(&self, request: &ChatRequest) -> TokenCount {
        let mut tokens = REPLY_PRIMER_TOKENS;
        for message in &request.messages {
            tokens = tokens.saturating_add(MESSAGE_OVERHEAD_TOKENS);
            for part in &message.content {
                tokens = tokens.saturating_add(match part {
                    ChatContentPart::Text { text } => self.count_text(text),
                    ChatContentPart::Image { .. } => IMAGE_TOKEN_ESTIMATE,
                    ChatContentPart::File { name, .. } => FILE_TOKEN_ESTIMATE
                        .saturating_add(name.as_deref().map_or(0, |value| self.count_text(value))),
                });
            }
            for call in &message.tool_calls {
                tokens = tokens
                    .saturating_add(self.count_text(&call.id))
                    .saturating_add(self.count_text(&call.name))
                    .saturating_add(self.count_text(&call.arguments));
            }
            for block in &message.reasoning {
                tokens = tokens
                    .saturating_add(self.count_text(&block.text))
                    .saturating_add(
                        block
                            .signature
                            .as_deref()
                            .map_or(0, |value| self.count_text(value)),
                    )
                    .saturating_add(
                        block
                            .encrypted_content
                            .as_deref()
                            .map_or(0, |value| self.count_text(value)),
                    );
            }
        }
        for tool in &request.tools {
            let encoded = serde_json::to_string(tool).unwrap_or_default();
            tokens = tokens
                .saturating_add(self.count_text(&encoded))
                .saturating_add(TOOL_OVERHEAD_TOKENS);
        }
        TokenCount {
            input_tokens: tokens,
            source: TokenCountSource::LocalTokenizer,
        }
    }

    fn count_text(&self, text: &str) -> u64 {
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
