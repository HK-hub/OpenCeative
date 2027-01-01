//! 基于成熟 `tiktoken-rs` 的模型感知 token 计数适配器。

use std::num::NonZeroUsize;
use std::sync::{LazyLock, Mutex};

use lru::LruCache;
use tiktoken_rs::{
    CoreBPE, cl100k_base, o200k_base_singleton, o200k_harmony, p50k_base, r50k_base,
};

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

/// 本地 `tiktoken-rs` 词表选择：按模型族选择编码，减少跨厂商估算偏差。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TiktokenEncoding {
    /// `o200k_base`（gpt-4o/gpt-5/o1/o3/o4 等）。
    O200kBase,
    /// `o200k_harmony`（Harmony 系列模型）。
    O200kHarmony,
    /// `cl100k_base`（Claude/Gemini/gpt-4/gpt-3.5 等兼容估算）。
    Cl100kBase,
    /// `p50k_base`（text-davinci/code-davinci 等）。
    P50kBase,
    /// `r50k_base`（davinci/curie/babbage/ada 等）。
    R50kBase,
}

impl TiktokenEncoding {
    /// 按模型族选择本地词表；未知模型保守回退 `o200k_base`。
    pub fn for_model(model: &str) -> Self {
        let lower = model.to_ascii_lowercase();
        if lower.contains("o200k") || lower.contains("harmony") {
            Self::O200kHarmony
        } else if lower.contains("gpt-5")
            || lower.contains("gpt-4o")
            || lower.contains("o1")
            || lower.contains("o3")
            || lower.contains("o4")
        {
            Self::O200kBase
        } else if lower.contains("claude")
            || lower.contains("gemini")
            || lower.contains("gpt-4")
            || lower.contains("gpt-3.5")
        {
            Self::Cl100kBase
        } else if lower.contains("text-davinci")
            || lower.contains("code-davinci")
            || lower.contains("p50k")
        {
            Self::P50kBase
        } else if lower.contains("davinci")
            || lower.contains("curie")
            || lower.contains("babbage")
            || lower.contains("ada")
        {
            Self::R50kBase
        } else {
            Self::O200kBase
        }
    }

    /// 稳定编码名（诊断与缓存键）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::O200kBase => "o200k_base",
            Self::O200kHarmony => "o200k_harmony",
            Self::Cl100kBase => "cl100k_base",
            Self::P50kBase => "p50k_base",
            Self::R50kBase => "r50k_base",
        }
    }
}

static O200K_HARMONY: LazyLock<Option<CoreBPE>> = LazyLock::new(|| o200k_harmony().ok());
static CL100K_BASE: LazyLock<Option<CoreBPE>> = LazyLock::new(|| cl100k_base().ok());
static P50K_BASE: LazyLock<Option<CoreBPE>> = LazyLock::new(|| p50k_base().ok());
static R50K_BASE: LazyLock<Option<CoreBPE>> = LazyLock::new(|| r50k_base().ok());

/// 按模型选择 `tiktoken-rs` 词表的输入计数器；只做请求投影与缓存，不实现分词算法。
#[derive(Debug)]
pub(crate) struct TiktokenInputCounter {
    cache: Mutex<LruCache<(TiktokenEncoding, String), u64>>,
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
    /// 按请求模型选择词表并统计统一聊天请求的输入 token。
    pub(crate) fn count_for_model(&self, request: &ChatRequest) -> TokenCount {
        let encoding = TiktokenEncoding::for_model(&request.model);
        let mut tokens = REPLY_PRIMER_TOKENS;
        for message in &request.messages {
            tokens = tokens.saturating_add(MESSAGE_OVERHEAD_TOKENS);
            for part in &message.content {
                tokens = tokens.saturating_add(match part {
                    ChatContentPart::Text { text } => self.count_text(encoding, text),
                    ChatContentPart::Image { .. } => IMAGE_TOKEN_ESTIMATE,
                    ChatContentPart::File { name, .. } => FILE_TOKEN_ESTIMATE.saturating_add(
                        name.as_deref()
                            .map_or(0, |value| self.count_text(encoding, value)),
                    ),
                });
            }
            for call in &message.tool_calls {
                tokens = tokens
                    .saturating_add(self.count_text(encoding, &call.id))
                    .saturating_add(self.count_text(encoding, &call.name))
                    .saturating_add(self.count_text(encoding, &call.arguments));
            }
            for block in &message.reasoning {
                tokens = tokens
                    .saturating_add(self.count_text(encoding, &block.text))
                    .saturating_add(
                        block
                            .signature
                            .as_deref()
                            .map_or(0, |value| self.count_text(encoding, value)),
                    )
                    .saturating_add(
                        block
                            .encrypted_content
                            .as_deref()
                            .map_or(0, |value| self.count_text(encoding, value)),
                    );
            }
        }
        for tool in &request.tools {
            let encoded = serde_json::to_string(tool).unwrap_or_default();
            tokens = tokens
                .saturating_add(self.count_text(encoding, &encoded))
                .saturating_add(TOOL_OVERHEAD_TOKENS);
        }
        TokenCount {
            input_tokens: tokens,
            source: TokenCountSource::LocalTokenizer,
        }
    }

    fn count_text(&self, encoding: TiktokenEncoding, text: &str) -> u64 {
        if text.is_empty() {
            return 0;
        }
        let cacheable = text.len() <= MAX_CACHED_TEXT_BYTES;
        let key = (encoding, text.to_owned());
        if cacheable && let Some(cached) = self.lock_cache().get(&key).copied() {
            return cached;
        }
        let tokens = encode_len(encoding, text);
        if cacheable {
            self.lock_cache().put(key, tokens);
        }
        tokens
    }

    fn lock_cache(&self) -> std::sync::MutexGuard<'_, LruCache<(TiktokenEncoding, String), u64>> {
        self.cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn encode_len(encoding: TiktokenEncoding, text: &str) -> u64 {
    let tokens = match encoding {
        TiktokenEncoding::O200kBase => Some(
            o200k_base_singleton()
                .encode_with_special_tokens(text)
                .len(),
        ),
        TiktokenEncoding::O200kHarmony => O200K_HARMONY
            .as_ref()
            .map(|bpe| bpe.encode_with_special_tokens(text).len()),
        TiktokenEncoding::Cl100kBase => CL100K_BASE
            .as_ref()
            .map(|bpe| bpe.encode_with_special_tokens(text).len()),
        TiktokenEncoding::P50kBase => P50K_BASE
            .as_ref()
            .map(|bpe| bpe.encode_with_special_tokens(text).len()),
        TiktokenEncoding::R50kBase => R50K_BASE
            .as_ref()
            .map(|bpe| bpe.encode_with_special_tokens(text).len()),
    };
    let len = tokens.unwrap_or_else(|| {
        o200k_base_singleton()
            .encode_with_special_tokens(text)
            .len()
    });
    u64::try_from(len).unwrap_or(u64::MAX)
}
