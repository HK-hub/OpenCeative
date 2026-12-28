//! Provider 缓存计划与 token 计数值对象。

use serde::{Deserialize, Serialize};

/// 协议无关的 Prompt Cache 计划。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptCachePlan {
    /// OpenAI Chat/Responses 使用的稳定路由键。
    pub key: Option<String>,
    /// 是否在 Anthropic 系统提示与最后一个工具上写入缓存断点。
    pub stable_prefix: bool,
}

/// Token 计数来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenCountSource {
    /// 本地成熟 tokenizer 实现（当前为 `tiktoken-rs`）。
    LocalTokenizer,
    /// 厂商官方 token counting API。
    ProviderApi,
}

/// 输入 token 精确计数结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenCount {
    /// 输入 token 数。
    pub input_tokens: u64,
    /// 计数来源。
    pub source: TokenCountSource,
}
