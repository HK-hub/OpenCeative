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
    OpenAiChat,
    /// OpenAI Responses API。
    OpenAiResponses,
    /// Anthropic Messages API。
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
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderConfig")
            .field("protocol", &self.protocol)
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("max_tokens", &self.max_tokens)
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
        }
    }

    /// 覆盖最大输出 token 数。
    pub fn with_max_tokens(mut self, max_tokens: u64) -> Self {
        self.max_tokens = max_tokens;
        self
    }
}
