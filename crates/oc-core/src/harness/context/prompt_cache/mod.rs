//! Prompt Cache 策略：稳定前缀指纹与协议无关缓存计划。

mod strategy;
mod types;

pub use strategy::{
    DefaultPromptCacheStrategy, DisabledPromptCacheStrategy, PromptCacheStrategy,
    build_prompt_cache_strategy,
};
pub use types::PromptCacheRequest;
