//! 默认前缀指纹策略与禁用策略。

use std::sync::Arc;

use ring::digest::{Context as DigestContext, SHA256};

use crate::harness::provider::PromptCachePlan;
use crate::harness::settings::HarnessSettings;

use super::types::PromptCacheRequest;

const PROMPT_CACHE_KEY_PREFIX: &str = "opencreative:";
const PROMPT_CACHE_KEY_VERSION: &[u8] = b"opencreative.prompt-cache.v1";
const PROMPT_CACHE_KEY_HASH_BYTES: usize = 16;
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
const HEX_HIGH_SHIFT: u8 = 4;
const HEX_LOW_MASK: u8 = 0x0f;

/// Prompt Cache 策略端口。
pub trait PromptCacheStrategy: Send + Sync {
    /// 为当前请求生成缓存计划；返回 `None` 表示不启用缓存字段。
    fn plan(&self, request: &PromptCacheRequest<'_>) -> Option<PromptCachePlan>;
}

/// 基于模型、系统提示与工具声明指纹的默认策略。
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultPromptCacheStrategy;

impl PromptCacheStrategy for DefaultPromptCacheStrategy {
    fn plan(&self, request: &PromptCacheRequest<'_>) -> Option<PromptCachePlan> {
        if !request.supports_prompt_cache
            || (request.system_prompt.trim().is_empty() && request.tools.is_empty())
        {
            return None;
        }
        Some(PromptCachePlan {
            key: Some(stable_prefix_key(request)),
            stable_prefix: true,
        })
    }
}

/// 显式禁用 Prompt Cache 的策略。
#[derive(Debug, Default, Clone, Copy)]
pub struct DisabledPromptCacheStrategy;

impl PromptCacheStrategy for DisabledPromptCacheStrategy {
    fn plan(&self, _request: &PromptCacheRequest<'_>) -> Option<PromptCachePlan> {
        None
    }
}

/// 根据 Harness 设置构建默认策略。
pub fn build_prompt_cache_strategy(settings: &HarnessSettings) -> Arc<dyn PromptCacheStrategy> {
    if settings.prompt_cache_enabled {
        Arc::new(DefaultPromptCacheStrategy)
    } else {
        Arc::new(DisabledPromptCacheStrategy)
    }
}

fn stable_prefix_key(request: &PromptCacheRequest<'_>) -> String {
    let mut hasher = DigestContext::new(&SHA256);
    update_field(&mut hasher, PROMPT_CACHE_KEY_VERSION);
    update_field(&mut hasher, request.model.as_bytes());
    update_field(&mut hasher, request.system_prompt.as_bytes());
    for tool in request.tools {
        update_field(&mut hasher, tool.name.as_bytes());
        update_field(&mut hasher, tool.description.as_bytes());
        update_field(&mut hasher, tool.parameters.to_string().as_bytes());
    }
    let digest = hasher.finish();
    let mut key = String::with_capacity(
        PROMPT_CACHE_KEY_PREFIX.len() + PROMPT_CACHE_KEY_HASH_BYTES.saturating_mul(2),
    );
    key.push_str(PROMPT_CACHE_KEY_PREFIX);
    for byte in &digest.as_ref()[..PROMPT_CACHE_KEY_HASH_BYTES] {
        key.push(HEX_DIGITS[(byte >> HEX_HIGH_SHIFT) as usize] as char);
        key.push(HEX_DIGITS[(byte & HEX_LOW_MASK) as usize] as char);
    }
    key
}

fn update_field(hasher: &mut DigestContext, value: &[u8]) {
    hasher.update(&(value.len() as u64).to_le_bytes());
    hasher.update(value);
}
