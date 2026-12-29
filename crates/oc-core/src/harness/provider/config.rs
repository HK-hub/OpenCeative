//! Provider 协议标识与实例化配置。

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::harness::credentials::SecretString;

/// 协议适配器默认最大输出 token 数。
pub const DEFAULT_PROVIDER_MAX_TOKENS: u64 = 4_096;

/// Provider 协议标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderProtocol {
    /// OpenAI Chat Completions。
    #[serde(rename = "openai_chat")]
    OpenAiChat,
    /// OpenAI Responses API。
    #[serde(rename = "openai_responses")]
    OpenAiResponses,
    /// Anthropic Messages API。
    #[serde(rename = "anthropic_messages")]
    AnthropicMessages,
}

impl ProviderProtocol {
    /// 转为配置值字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiChat => "openai_chat",
            Self::OpenAiResponses => "openai_responses",
            Self::AnthropicMessages => "anthropic_messages",
        }
    }

    /// 从配置值解析协议。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai_chat" => Some(Self::OpenAiChat),
            "openai_responses" => Some(Self::OpenAiResponses),
            "anthropic_messages" => Some(Self::AnthropicMessages),
            _ => None,
        }
    }
}

/// Provider 实例化配置；`Debug` 对密钥脱敏。
#[derive(Clone)]
pub struct ProviderConfig {
    /// 协议类型。
    pub protocol: ProviderProtocol,
    /// 端点 base URL。
    pub base_url: String,
    /// API Key 秘密值。
    pub api_key: SecretString,
    /// 请求的最大输出 token 数。
    pub max_tokens: u64,
    /// 是否启用 Provider 原生 Web Search 工具。
    pub native_web_search: bool,
    /// OpenAI Responses 可选的 `prompt_cache_retention` 值（例如 `24h`）。
    pub prompt_cache_retention: Option<String>,
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderConfig")
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("max_tokens", &self.max_tokens)
            .field("native_web_search", &self.native_web_search)
            .field("prompt_cache_retention", &self.prompt_cache_retention)
            .finish()
    }
}

impl ProviderConfig {
    /// 创建默认最大输出配置。
    pub fn new(
        protocol: ProviderProtocol,
        base_url: impl Into<String>,
        api_key: SecretString,
    ) -> Self {
        Self {
            protocol,
            base_url: base_url.into(),
            api_key,
            max_tokens: DEFAULT_PROVIDER_MAX_TOKENS,
            native_web_search: false,
            prompt_cache_retention: None,
        }
    }

    /// 覆盖最大输出 token 数。
    pub fn with_max_tokens(mut self, max_tokens: u64) -> Self {
        self.max_tokens = max_tokens;
        self
    }

    /// 启用或禁用 Provider 原生 Web Search 工具。
    pub fn with_native_web_search(mut self, enabled: bool) -> Self {
        self.native_web_search = enabled;
        self
    }

    /// 设置 OpenAI Responses 的 Prompt Cache 保留策略。
    pub fn with_prompt_cache_retention(mut self, retention: Option<String>) -> Self {
        self.prompt_cache_retention = retention;
        self
    }
}
