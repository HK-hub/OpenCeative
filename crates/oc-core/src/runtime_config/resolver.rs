//! 运行时配置组装：分别解析 Harness 设置、Provider 与 MCP 配置。

use oc_agent::AgentSettings;

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_AGENT_MAX_MODEL_CALLS, KEY_HARNESS_AUTO_COMPACT,
    KEY_HARNESS_CONTEXT_WINDOW_TOKENS, KEY_HARNESS_DEFAULT_MODEL, KEY_HARNESS_KEEP_RECENT_TOKENS,
    KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS, KEY_HARNESS_RESERVE_TOKENS, KEY_HARNESS_SYSTEM_PROMPT,
    KEY_MCP_SERVERS, KEY_PROVIDER_ANTHROPIC_API_KEY, KEY_PROVIDER_ANTHROPIC_BASE_URL,
    KEY_PROVIDER_OPENAI_API_KEY, KEY_PROVIDER_OPENAI_BASE_URL, KEY_PROVIDER_PROTOCOL,
    KEY_TOOLS_COMMAND_TIMEOUT_MS, KEY_TOOLS_MAX_FILE_READ_BYTES, KEY_TOOLS_MAX_LIST_ENTRIES,
    KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, KEY_TOOLS_WEB_FETCH_MAX_BYTES, KEY_TOOLS_WEB_FETCH_MAX_CHARS,
    KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS,
    KEY_TOOLS_WEB_FETCH_USER_AGENT, KEY_TOOLS_WEB_SEARCH_API_KEY, KEY_TOOLS_WEB_SEARCH_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, KEY_TOOLS_WEB_SEARCH_PROVIDER,
    KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
};
use crate::harness::mcp::McpServerConfig;
use crate::harness::provider::ProviderProtocol;
use crate::harness::settings::HarnessSettings;

use super::readers::{
    bool_value, invalid_value, optional_string, string_value, u64_value, usize_value,
};
use super::types::{RuntimeConfig, RuntimeConfigError};

struct ProviderRuntime {
    protocol: ProviderProtocol,
    openai_base_url: String,
    anthropic_base_url: String,
    openai_credential_ref: Option<String>,
    anthropic_credential_ref: Option<String>,
}

struct WebSettings {
    fetch_timeout_ms: u64,
    fetch_max_bytes: usize,
    fetch_max_chars: usize,
    fetch_max_redirects: u32,
    fetch_user_agent: String,
    search_provider: String,
    search_base_url: String,
    search_credential_ref: String,
    search_timeout_ms: u64,
    search_max_results: usize,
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
        Ok(Self {
            settings,
            provider_protocol: provider.protocol,
            openai_base_url: provider.openai_base_url,
            anthropic_base_url: provider.anthropic_base_url,
            openai_credential_ref: provider.openai_credential_ref,
            anthropic_credential_ref: provider.anthropic_credential_ref,
            mcp_servers,
        })
    }
}

async fn resolve_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HarnessSettings, RuntimeConfigError> {
    let mut settings = resolve_base_settings(resolver, scope).await?;
    let web = resolve_web_settings(resolver, scope).await?;
    settings.web_fetch_timeout_ms = web.fetch_timeout_ms;
    settings.web_fetch_max_bytes = web.fetch_max_bytes;
    settings.web_fetch_max_chars = web.fetch_max_chars;
    settings.web_fetch_max_redirects = web.fetch_max_redirects;
    settings.web_fetch_user_agent = web.fetch_user_agent;
    settings.web_search_provider = web.search_provider;
    settings.web_search_base_url = web.search_base_url;
    settings.web_search_credential_ref = web.search_credential_ref;
    settings.web_search_timeout_ms = web.search_timeout_ms;
    settings.web_search_max_results = web.search_max_results;
    settings.validate()?;
    Ok(settings)
}

async fn resolve_base_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HarnessSettings, RuntimeConfigError> {
    let max_model_calls = u64_value(resolver, KEY_AGENT_MAX_MODEL_CALLS, scope).await?;
    Ok(HarnessSettings {
        default_model: string_value(resolver, KEY_HARNESS_DEFAULT_MODEL, scope).await?,
        system_prompt: string_value(resolver, KEY_HARNESS_SYSTEM_PROMPT, scope).await?,
        agent: AgentSettings {
            max_model_calls: u32::try_from(max_model_calls)
                .map_err(|_| invalid_value(KEY_AGENT_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?,
        },
        command_timeout_ms: u64_value(resolver, KEY_TOOLS_COMMAND_TIMEOUT_MS, scope).await?,
        max_file_read_bytes: usize_value(resolver, KEY_TOOLS_MAX_FILE_READ_BYTES, scope).await?,
        max_tool_output_chars: usize_value(resolver, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, scope)
            .await?,
        max_list_entries: usize_value(resolver, KEY_TOOLS_MAX_LIST_ENTRIES, scope).await?,
        auto_compact: bool_value(resolver, KEY_HARNESS_AUTO_COMPACT, scope).await?,
        context_window_tokens: u64_value(resolver, KEY_HARNESS_CONTEXT_WINDOW_TOKENS, scope)
            .await?,
        reserve_tokens: u64_value(resolver, KEY_HARNESS_RESERVE_TOKENS, scope).await?,
        keep_recent_tokens: u64_value(resolver, KEY_HARNESS_KEEP_RECENT_TOKENS, scope).await?,
        max_compaction_input_chars: usize_value(
            resolver,
            KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS,
            scope,
        )
        .await?,
        ..HarnessSettings::default()
    })
}

async fn resolve_web_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<WebSettings, RuntimeConfigError> {
    let redirects = u64_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, scope).await?;
    Ok(WebSettings {
        fetch_timeout_ms: u64_value(resolver, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS, scope).await?,
        fetch_max_bytes: usize_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_BYTES, scope).await?,
        fetch_max_chars: usize_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_CHARS, scope).await?,
        fetch_max_redirects: u32::try_from(redirects)
            .map_err(|_| invalid_value(KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, "超出 u32 可表示范围"))?,
        fetch_user_agent: string_value(resolver, KEY_TOOLS_WEB_FETCH_USER_AGENT, scope).await?,
        search_provider: string_value(resolver, KEY_TOOLS_WEB_SEARCH_PROVIDER, scope).await?,
        search_base_url: string_value(resolver, KEY_TOOLS_WEB_SEARCH_BASE_URL, scope).await?,
        search_credential_ref: string_value(resolver, KEY_TOOLS_WEB_SEARCH_API_KEY, scope).await?,
        search_timeout_ms: u64_value(resolver, KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS, scope).await?,
        search_max_results: usize_value(resolver, KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, scope).await?,
    })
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
    Ok(ProviderRuntime {
        protocol,
        openai_base_url: string_value(resolver, KEY_PROVIDER_OPENAI_BASE_URL, scope).await?,
        anthropic_base_url: string_value(resolver, KEY_PROVIDER_ANTHROPIC_BASE_URL, scope).await?,
        openai_credential_ref: optional_string(resolver, KEY_PROVIDER_OPENAI_API_KEY, scope)
            .await?,
        anthropic_credential_ref: optional_string(resolver, KEY_PROVIDER_ANTHROPIC_API_KEY, scope)
            .await?,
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
