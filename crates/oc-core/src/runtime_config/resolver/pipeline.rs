//! 运行时配置解析入口：汇总 Harness 设置、Provider、MCP 与 Provider 弹性配置。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_MCP_SERVERS, KEY_PROVIDER_ANTHROPIC_API_KEY,
    KEY_PROVIDER_ANTHROPIC_BASE_URL, KEY_PROVIDER_NATIVE_WEB_SEARCH, KEY_PROVIDER_OPENAI_API_KEY,
    KEY_PROVIDER_OPENAI_BASE_URL, KEY_PROVIDER_PROMPT_CACHE_RETENTION, KEY_PROVIDER_PROTOCOL,
};
use crate::harness::mcp::McpServerConfig;
use crate::harness::provider::ProviderProtocol;
use crate::harness::settings::HarnessSettings;
use crate::runtime_config::provider_resilience::resolve_provider_resilience;
use crate::runtime_config::readers::{bool_value, invalid_value, optional_string, string_value};
use crate::runtime_config::types::{RuntimeConfig, RuntimeConfigError};

use super::base_settings::resolve_base_settings;
use super::web_search::{resolve_fetch_settings, resolve_web_search_settings};

struct ProviderRuntime {
    protocol: ProviderProtocol,
    openai_base_url: String,
    anthropic_base_url: String,
    openai_credential_ref: Option<String>,
    anthropic_credential_ref: Option<String>,
    native_web_search: bool,
    prompt_cache_retention: Option<String>,
}

impl RuntimeConfig {
    /// 按有效作用域解析全部运行时配置。
    pub async fn resolve(
        resolver: &dyn ConfigResolver,
        scope: &EffectiveScope,
    ) -> Result<Self, RuntimeConfigError> {
        let settings = resolve_settings(resolver, scope).await?;
        let provider = resolve_provider(resolver, scope).await?;
        let mcp_servers = resolve_mcp_servers(resolver, scope).await?;
        let provider_resilience = resolve_provider_resilience(resolver, scope).await?;
        Ok(Self {
            settings,
            provider_protocol: provider.protocol,
            openai_base_url: provider.openai_base_url,
            anthropic_base_url: provider.anthropic_base_url,
            openai_credential_ref: provider.openai_credential_ref,
            anthropic_credential_ref: provider.anthropic_credential_ref,
            native_web_search: provider.native_web_search,
            prompt_cache_retention: provider.prompt_cache_retention,
            mcp_servers,
            provider_resilience,
        })
    }
}

async fn resolve_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HarnessSettings, RuntimeConfigError> {
    let mut settings = resolve_base_settings(resolver, scope).await?;
    let fetch = resolve_fetch_settings(resolver, scope).await?;
    settings.web_fetch_timeout_ms = fetch.timeout_ms;
    settings.web_fetch_max_bytes = fetch.max_bytes;
    settings.web_fetch_max_chars = fetch.max_chars;
    settings.web_fetch_max_redirects = fetch.max_redirects;
    settings.web_fetch_user_agent = fetch.user_agent;
    settings.web_search = resolve_web_search_settings(resolver, scope).await?;
    settings.validate()?;
    Ok(settings)
}

async fn resolve_provider(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<ProviderRuntime, RuntimeConfigError> {
    let protocol_raw = string_value(resolver, KEY_PROVIDER_PROTOCOL, scope).await?;
    let protocol = ProviderProtocol::parse(&protocol_raw).ok_or_else(|| {
        invalid_value(
            KEY_PROVIDER_PROTOCOL,
            format!("不支持的协议：{protocol_raw}"),
        )
    })?;
    let retention_raw = string_value(resolver, KEY_PROVIDER_PROMPT_CACHE_RETENTION, scope).await?;
    let prompt_cache_retention = match retention_raw.as_str() {
        "off" => None,
        "in_memory" | "24h" => Some(retention_raw),
        other => {
            return Err(invalid_value(
                KEY_PROVIDER_PROMPT_CACHE_RETENTION,
                format!("不支持的 Prompt Cache 保留策略：{other}"),
            ));
        }
    };
    Ok(ProviderRuntime {
        protocol,
        openai_base_url: string_value(resolver, KEY_PROVIDER_OPENAI_BASE_URL, scope).await?,
        anthropic_base_url: string_value(resolver, KEY_PROVIDER_ANTHROPIC_BASE_URL, scope).await?,
        openai_credential_ref: optional_string(resolver, KEY_PROVIDER_OPENAI_API_KEY, scope)
            .await?,
        anthropic_credential_ref: optional_string(resolver, KEY_PROVIDER_ANTHROPIC_API_KEY, scope)
            .await?,
        native_web_search: bool_value(resolver, KEY_PROVIDER_NATIVE_WEB_SEARCH, scope).await?,
        prompt_cache_retention,
    })
}

async fn resolve_mcp_servers(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<Vec<McpServerConfig>, RuntimeConfigError> {
    let resolved = resolver.resolve(KEY_MCP_SERVERS, scope).await?;
    let servers: Vec<McpServerConfig> =
        serde_json::from_value(resolved.value).map_err(|error| {
            invalid_value(KEY_MCP_SERVERS, format!("解析 MCP 服务器配置失败：{error}"))
        })?;
    for server in &servers {
        server
            .validate()
            .map_err(|error| invalid_value(KEY_MCP_SERVERS, error.to_string()))?;
    }
    Ok(servers)
}
