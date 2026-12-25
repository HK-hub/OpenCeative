//! Web 搜索配置：provider 选择、全局预算与每 provider 端点/凭据引用。

use serde::{Deserialize, Serialize};

use crate::harness::credentials::parse_credential_reference;

use super::search::{MAX_WEB_SEARCH_RESULTS, WebSearchProviderId};
use super::security::parse_public_url;

/// Web 搜索默认总超时（毫秒）。
pub const DEFAULT_WEB_SEARCH_TIMEOUT_MS: u64 = 30_000;
/// Web 搜索默认返回结果数。
pub const DEFAULT_WEB_SEARCH_MAX_RESULTS: usize = 10;
/// 默认 Web 搜索 provider（免密钥）。
pub const DEFAULT_WEB_SEARCH_PROVIDER: WebSearchProviderId = WebSearchProviderId::DuckDuckGo;

/// 单个搜索 provider 的端点与凭据配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchProviderSettings {
    /// 搜索 API 端点 URL。
    pub base_url: String,
    /// API Key 凭据引用；免密钥 provider 为 `None`。
    pub credential_ref: Option<String>,
}

impl WebSearchProviderSettings {
    /// 使用 provider 默认端点与默认环境变量凭据引用构造配置。
    pub fn for_provider(id: WebSearchProviderId) -> Self {
        Self {
            base_url: id.default_endpoint().to_owned(),
            credential_ref: id
                .credential_env()
                .map(|name| format!("credential:env/{name}")),
        }
    }
}

/// Web 搜索配置集合。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchSettings {
    /// 当前启用的 provider。
    pub provider: WebSearchProviderId,
    /// 单次搜索总超时（毫秒）。
    pub timeout_ms: u64,
    /// 单次搜索最大返回结果数。
    pub max_results: usize,
    /// DuckDuckGo 配置（免密钥）。
    pub duckduckgo: WebSearchProviderSettings,
    /// Brave Search API 配置。
    pub brave: WebSearchProviderSettings,
    /// Tavily Search API 配置。
    pub tavily: WebSearchProviderSettings,
    /// Exa Search API 配置。
    pub exa: WebSearchProviderSettings,
    /// Firecrawl Search API 配置。
    pub firecrawl: WebSearchProviderSettings,
    /// Perplexity Search API 配置。
    pub perplexity: WebSearchProviderSettings,
}

impl Default for WebSearchSettings {
    fn default() -> Self {
        Self {
            provider: DEFAULT_WEB_SEARCH_PROVIDER,
            timeout_ms: DEFAULT_WEB_SEARCH_TIMEOUT_MS,
            max_results: DEFAULT_WEB_SEARCH_MAX_RESULTS,
            duckduckgo: WebSearchProviderSettings::for_provider(WebSearchProviderId::DuckDuckGo),
            brave: WebSearchProviderSettings::for_provider(WebSearchProviderId::Brave),
            tavily: WebSearchProviderSettings::for_provider(WebSearchProviderId::Tavily),
            exa: WebSearchProviderSettings::for_provider(WebSearchProviderId::Exa),
            firecrawl: WebSearchProviderSettings::for_provider(WebSearchProviderId::Firecrawl),
            perplexity: WebSearchProviderSettings::for_provider(WebSearchProviderId::Perplexity),
        }
    }
}

impl WebSearchSettings {
    /// 返回当前选中 provider 的配置。
    pub fn selected(&self) -> &WebSearchProviderSettings {
        match self.provider {
            WebSearchProviderId::DuckDuckGo => &self.duckduckgo,
            WebSearchProviderId::Brave => &self.brave,
            WebSearchProviderId::Tavily => &self.tavily,
            WebSearchProviderId::Exa => &self.exa,
            WebSearchProviderId::Firecrawl => &self.firecrawl,
            WebSearchProviderId::Perplexity => &self.perplexity,
        }
    }

    /// 返回全部 provider 配置，供配置校验与设置页遍历。
    pub fn provider_settings(&self) -> [(WebSearchProviderId, &WebSearchProviderSettings); 6] {
        [
            (WebSearchProviderId::DuckDuckGo, &self.duckduckgo),
            (WebSearchProviderId::Brave, &self.brave),
            (WebSearchProviderId::Tavily, &self.tavily),
            (WebSearchProviderId::Exa, &self.exa),
            (WebSearchProviderId::Firecrawl, &self.firecrawl),
            (WebSearchProviderId::Perplexity, &self.perplexity),
        ]
    }

    /// 校验预算、全部 provider 端点与凭据引用。
    pub fn validate(&self) -> Result<(), WebSearchSettingsError> {
        if self.timeout_ms == 0 {
            return Err(WebSearchSettingsError::ZeroTimeout);
        }
        if self.max_results == 0 || self.max_results > MAX_WEB_SEARCH_RESULTS {
            return Err(WebSearchSettingsError::InvalidMaxResults);
        }
        for (id, settings) in self.provider_settings() {
            parse_public_url(&settings.base_url)
                .map_err(|_| WebSearchSettingsError::InvalidBaseUrl(id))?;
            if !id.requires_credential() {
                continue;
            }
            let reference = settings
                .credential_ref
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or(WebSearchSettingsError::MissingCredential(id))?;
            parse_credential_reference(reference)
                .map_err(|_| WebSearchSettingsError::InvalidCredential(id))?;
        }
        Ok(())
    }
}

/// Web 搜索配置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebSearchSettingsError {
    /// 总超时为 0。
    #[error("timeout_ms 必须大于 0")]
    ZeroTimeout,
    /// 结果数不在允许范围。
    #[error("max_results 必须在 1..={MAX_WEB_SEARCH_RESULTS} 范围内")]
    InvalidMaxResults,
    /// 端点 URL 非法或指向非公网地址。
    #[error("{0} 的 base_url 非法或不是公网 http(s) 地址")]
    InvalidBaseUrl(WebSearchProviderId),
    /// 带密钥 provider 缺少凭据引用。
    #[error("{0} 缺少 api_key 凭据引用")]
    MissingCredential(WebSearchProviderId),
    /// 凭据引用格式非法。
    #[error("{0} 的 api_key 必须是合法的 credential: 引用")]
    InvalidCredential(WebSearchProviderId),
}
