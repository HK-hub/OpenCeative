//! Web 搜索配置：provider/auto 选择、全局预算与每 provider 端点/凭据引用。

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::harness::credentials::parse_credential_reference;

use super::search::{MAX_WEB_SEARCH_RESULTS, WebSearchProviderId};
use super::security::parse_public_url;
use super::types::WebSearchAutoStrategy;

/// Web 搜索默认总超时（毫秒）。
pub const DEFAULT_WEB_SEARCH_TIMEOUT_MS: u64 = 30_000;
/// Web 搜索默认返回结果数。
pub const DEFAULT_WEB_SEARCH_MAX_RESULTS: usize = 10;
/// 默认 Web 搜索选择（具体 DuckDuckGo，免密钥）。
pub const DEFAULT_WEB_SEARCH_PROVIDER: WebSearchSelection =
    WebSearchSelection::Provider(WebSearchProviderId::DuckDuckGo);
/// auto 模式 provider 失败后的默认冷却时间（毫秒）。
pub const DEFAULT_WEB_SEARCH_AUTO_COOLDOWN_MS: u64 = 60_000;
/// auto 模式 provider 冷却时间上限（毫秒，1 小时）。
pub const MAX_WEB_SEARCH_AUTO_COOLDOWN_MS: u64 = 3_600_000;
/// auto 模式同一 provider 的默认额外重试次数。
pub const DEFAULT_WEB_SEARCH_AUTO_MAX_RETRIES: u32 = 1;
/// auto 模式同一 provider 的额外重试次数上限。
pub const MAX_WEB_SEARCH_AUTO_MAX_RETRIES: u32 = 3;

/// Web 搜索选择：指定具体 provider 或显式开启 auto。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebSearchSelection {
    /// 自动从可用 provider 中选择并允许失败降级。
    Auto,
    /// 固定使用指定 provider（失败不自动切换）。
    Provider(WebSearchProviderId),
}

impl WebSearchSelection {
    /// 配置与日志中的稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Provider(id) => id.as_str(),
        }
    }

    /// 解析配置字符串；接受 `auto` 与内置 provider 规范标识。
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.trim().eq_ignore_ascii_case("auto") {
            Some(Self::Auto)
        } else {
            WebSearchProviderId::parse(raw).map(Self::Provider)
        }
    }

    /// 是否处于 auto 模式。
    pub const fn is_auto(self) -> bool {
        matches!(self, Self::Auto)
    }

    /// 返回具体 provider；auto 模式返回 `None`。
    pub const fn provider_id(self) -> Option<WebSearchProviderId> {
        match self {
            Self::Auto => None,
            Self::Provider(id) => Some(id),
        }
    }
}

impl fmt::Display for WebSearchSelection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for WebSearchSelection {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WebSearchSelection {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw)
            .ok_or_else(|| serde::de::Error::custom(format!("未知 Web 搜索 provider 选择：{raw}")))
    }
}

/// auto 模式配置：选择策略与候选顺序。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchAutoSettings {
    /// 候选选择策略。
    pub strategy: WebSearchAutoStrategy,
    /// 候选 provider 顺序（不允许为空或重复）。
    pub order: Vec<WebSearchProviderId>,
    /// 单个 provider 失败后的冷却时间（毫秒）；0 表示关闭冷却。
    pub cooldown_ms: u64,
    /// 同一 provider 内的额外重试次数。
    pub max_retries: u32,
}

impl Default for WebSearchAutoSettings {
    fn default() -> Self {
        Self {
            strategy: WebSearchAutoStrategy::Ordered,
            order: WebSearchProviderId::ALL.to_vec(),
            cooldown_ms: DEFAULT_WEB_SEARCH_AUTO_COOLDOWN_MS,
            max_retries: DEFAULT_WEB_SEARCH_AUTO_MAX_RETRIES,
        }
    }
}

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
    /// 当前选择：具体 provider 或显式 auto。
    pub provider: WebSearchSelection,
    /// 单次搜索总超时（毫秒）。
    pub timeout_ms: u64,
    /// 单次搜索最大返回结果数。
    pub max_results: usize,
    /// auto 模式策略与候选顺序。
    pub auto: WebSearchAutoSettings,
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
            auto: WebSearchAutoSettings::default(),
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
    /// 返回指定 provider 的端点与凭据配置。
    pub fn settings_for(&self, id: WebSearchProviderId) -> &WebSearchProviderSettings {
        match id {
            WebSearchProviderId::DuckDuckGo => &self.duckduckgo,
            WebSearchProviderId::Brave => &self.brave,
            WebSearchProviderId::Tavily => &self.tavily,
            WebSearchProviderId::Exa => &self.exa,
            WebSearchProviderId::Firecrawl => &self.firecrawl,
            WebSearchProviderId::Perplexity => &self.perplexity,
        }
    }

    /// 返回当前具体 provider；auto 模式返回 `None`。
    pub fn selected_provider(&self) -> Option<WebSearchProviderId> {
        self.provider.provider_id()
    }

    /// 返回全部 provider 配置，供配置校验与设置页遍历。
    pub fn provider_settings(&self) -> [(WebSearchProviderId, &WebSearchProviderSettings); 6] {
        WebSearchProviderId::ALL.map(|id| (id, self.settings_for(id)))
    }

    /// 校验预算、全部 provider 端点与凭据引用。
    pub fn validate(&self) -> Result<(), WebSearchSettingsError> {
        if self.timeout_ms == 0 {
            return Err(WebSearchSettingsError::ZeroTimeout);
        }
        if self.max_results == 0 || self.max_results > MAX_WEB_SEARCH_RESULTS {
            return Err(WebSearchSettingsError::InvalidMaxResults);
        }
        if self.auto.order.is_empty() {
            return Err(WebSearchSettingsError::EmptyAutoOrder);
        }
        if self.auto.cooldown_ms > MAX_WEB_SEARCH_AUTO_COOLDOWN_MS {
            return Err(WebSearchSettingsError::InvalidAutoCooldown);
        }
        if self.auto.max_retries > MAX_WEB_SEARCH_AUTO_MAX_RETRIES {
            return Err(WebSearchSettingsError::InvalidAutoMaxRetries);
        }
        let mut seen = std::collections::BTreeSet::new();
        for id in &self.auto.order {
            if !seen.insert(*id) {
                return Err(WebSearchSettingsError::DuplicateAutoProvider(*id));
            }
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
    /// auto 候选顺序为空。
    #[error("auto.order 不能为空")]
    EmptyAutoOrder,
    /// auto 候选顺序包含重复 provider。
    #[error("auto.order 包含重复 provider：{0}")]
    DuplicateAutoProvider(WebSearchProviderId),
    /// auto 冷却时间超过上限。
    #[error("auto.cooldown_ms 不能超过 {MAX_WEB_SEARCH_AUTO_COOLDOWN_MS}")]
    InvalidAutoCooldown,
    /// auto 同源重试次数超过上限。
    #[error("auto.max_retries 不能超过 {MAX_WEB_SEARCH_AUTO_MAX_RETRIES}")]
    InvalidAutoMaxRetries,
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
