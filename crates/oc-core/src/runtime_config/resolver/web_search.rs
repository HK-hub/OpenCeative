//! Web 抓取与多 Provider 搜索配置解析：选择器、auto 策略、顺序与各 Provider 端点/凭据引用。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_TOOLS_WEB_FETCH_MAX_BYTES, KEY_TOOLS_WEB_FETCH_MAX_CHARS,
    KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS,
    KEY_TOOLS_WEB_FETCH_USER_AGENT, KEY_TOOLS_WEB_SEARCH_AUTO_COOLDOWN_MS,
    KEY_TOOLS_WEB_SEARCH_AUTO_MAX_RETRIES, KEY_TOOLS_WEB_SEARCH_AUTO_ORDER,
    KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY, KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY,
    KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL, KEY_TOOLS_WEB_SEARCH_DUCKDUCKGO_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_EXA_API_KEY, KEY_TOOLS_WEB_SEARCH_EXA_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_FIRECRAWL_API_KEY, KEY_TOOLS_WEB_SEARCH_FIRECRAWL_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, KEY_TOOLS_WEB_SEARCH_PERPLEXITY_API_KEY,
    KEY_TOOLS_WEB_SEARCH_PERPLEXITY_BASE_URL, KEY_TOOLS_WEB_SEARCH_PROVIDER,
    KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY, KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
};
use crate::harness::web::{
    WebSearchAutoSettings, WebSearchAutoStrategy, WebSearchProviderId, WebSearchProviderSettings,
    WebSearchSelection, WebSearchSettings,
};
use crate::runtime_config::readers::{
    invalid_value, string_list_value, string_value, u64_value, usize_value,
};
use crate::runtime_config::types::RuntimeConfigError;

pub(super) struct FetchSettings {
    pub(super) timeout_ms: u64,
    pub(super) max_bytes: usize,
    pub(super) max_chars: usize,
    pub(super) max_redirects: u32,
    pub(super) user_agent: String,
}

struct ApiProviderSettings {
    brave: WebSearchProviderSettings,
    tavily: WebSearchProviderSettings,
    exa: WebSearchProviderSettings,
    firecrawl: WebSearchProviderSettings,
    perplexity: WebSearchProviderSettings,
}

pub(super) async fn resolve_fetch_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<FetchSettings, RuntimeConfigError> {
    let redirects = u64_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, scope).await?;
    Ok(FetchSettings {
        timeout_ms: u64_value(resolver, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS, scope).await?,
        max_bytes: usize_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_BYTES, scope).await?,
        max_chars: usize_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_CHARS, scope).await?,
        max_redirects: u32::try_from(redirects)
            .map_err(|_| invalid_value(KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, "超出 u32 可表示范围"))?,
        user_agent: string_value(resolver, KEY_TOOLS_WEB_FETCH_USER_AGENT, scope).await?,
    })
}

pub(super) async fn resolve_web_search_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<WebSearchSettings, RuntimeConfigError> {
    let provider = resolve_selection(resolver, scope).await?;
    let strategy = resolve_strategy(resolver, scope).await?;
    let order = resolve_auto_order(resolver, scope).await?;
    let cooldown_ms = u64_value(resolver, KEY_TOOLS_WEB_SEARCH_AUTO_COOLDOWN_MS, scope).await?;
    let max_retries =
        u32::try_from(u64_value(resolver, KEY_TOOLS_WEB_SEARCH_AUTO_MAX_RETRIES, scope).await?)
            .map_err(|_| {
                invalid_value(KEY_TOOLS_WEB_SEARCH_AUTO_MAX_RETRIES, "超出 u32 可表示范围")
            })?;
    let duckduckgo = resolve_duckduckgo(resolver, scope).await?;
    let api = resolve_api_providers(resolver, scope).await?;
    Ok(WebSearchSettings {
        provider,
        timeout_ms: u64_value(resolver, KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS, scope).await?,
        max_results: usize_value(resolver, KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, scope).await?,
        auto: WebSearchAutoSettings {
            strategy,
            order,
            cooldown_ms,
            max_retries,
        },
        duckduckgo,
        brave: api.brave,
        tavily: api.tavily,
        exa: api.exa,
        firecrawl: api.firecrawl,
        perplexity: api.perplexity,
    })
}

async fn resolve_selection(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<WebSearchSelection, RuntimeConfigError> {
    let raw = string_value(resolver, KEY_TOOLS_WEB_SEARCH_PROVIDER, scope).await?;
    WebSearchSelection::parse(&raw).ok_or_else(|| {
        invalid_value(
            KEY_TOOLS_WEB_SEARCH_PROVIDER,
            format!("不支持的搜索 provider：{raw}"),
        )
    })
}

async fn resolve_strategy(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<WebSearchAutoStrategy, RuntimeConfigError> {
    let raw = string_value(resolver, KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY, scope).await?;
    WebSearchAutoStrategy::parse(&raw).ok_or_else(|| {
        invalid_value(
            KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY,
            format!("不支持的 auto 策略：{raw}"),
        )
    })
}

async fn resolve_duckduckgo(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<WebSearchProviderSettings, RuntimeConfigError> {
    Ok(WebSearchProviderSettings {
        base_url: string_value(resolver, KEY_TOOLS_WEB_SEARCH_DUCKDUCKGO_BASE_URL, scope).await?,
        credential_ref: None,
    })
}

async fn resolve_api_providers(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<ApiProviderSettings, RuntimeConfigError> {
    Ok(ApiProviderSettings {
        brave: provider_settings(
            resolver,
            scope,
            KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL,
            KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY,
        )
        .await?,
        tavily: provider_settings(
            resolver,
            scope,
            KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL,
            KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY,
        )
        .await?,
        exa: provider_settings(
            resolver,
            scope,
            KEY_TOOLS_WEB_SEARCH_EXA_BASE_URL,
            KEY_TOOLS_WEB_SEARCH_EXA_API_KEY,
        )
        .await?,
        firecrawl: provider_settings(
            resolver,
            scope,
            KEY_TOOLS_WEB_SEARCH_FIRECRAWL_BASE_URL,
            KEY_TOOLS_WEB_SEARCH_FIRECRAWL_API_KEY,
        )
        .await?,
        perplexity: provider_settings(
            resolver,
            scope,
            KEY_TOOLS_WEB_SEARCH_PERPLEXITY_BASE_URL,
            KEY_TOOLS_WEB_SEARCH_PERPLEXITY_API_KEY,
        )
        .await?,
    })
}

async fn resolve_auto_order(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<Vec<WebSearchProviderId>, RuntimeConfigError> {
    let raw = string_list_value(resolver, KEY_TOOLS_WEB_SEARCH_AUTO_ORDER, scope).await?;
    raw.into_iter()
        .map(|value| {
            WebSearchProviderId::parse(&value).ok_or_else(|| {
                invalid_value(
                    KEY_TOOLS_WEB_SEARCH_AUTO_ORDER,
                    format!("不支持的 provider：{value}"),
                )
            })
        })
        .collect()
}

async fn provider_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
    base_url_key: &str,
    api_key_key: &str,
) -> Result<WebSearchProviderSettings, RuntimeConfigError> {
    Ok(WebSearchProviderSettings {
        base_url: string_value(resolver, base_url_key, scope).await?,
        credential_ref: Some(string_value(resolver, api_key_key, scope).await?),
    })
}
