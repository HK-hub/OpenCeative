//! 运行时配置组装：分别解析 Harness 设置、Provider 与 MCP 配置。

use oc_agent::AgentSettings;

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_AGENT_MAX_COST_MICROS, KEY_AGENT_MAX_MODEL_CALLS,
    KEY_AGENT_MAX_OUTPUT_TOKENS, KEY_AGENT_MAX_TOOL_CALLS, KEY_AGENT_MAX_TOTAL_TOKENS,
    KEY_AGENT_MAX_WALL_TIME_MS, KEY_CRON_CATCH_UP, KEY_CRON_ENABLED, KEY_CRON_MAX_AGE_DAYS,
    KEY_CRON_MAX_CONCURRENT, KEY_CRON_MAX_SCHEDULES, KEY_CRON_POLL_INTERVAL_MS,
    KEY_HARNESS_AUTO_COMPACT, KEY_HARNESS_CONTEXT_WINDOW_TOKENS, KEY_HARNESS_DEFAULT_MODEL,
    KEY_HARNESS_EXACT_TOKEN_COUNTING, KEY_HARNESS_IDENTITY_PROMPT, KEY_HARNESS_KEEP_RECENT_TOKENS,
    KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS, KEY_HARNESS_MAX_PARALLEL_TOOL_CALLS,
    KEY_HARNESS_PARALLEL_TOOL_CALLS, KEY_HARNESS_PROMPT_CACHE_ENABLED, KEY_HARNESS_PROMPT_TEMPLATE,
    KEY_HARNESS_RESERVE_TOKENS, KEY_MCP_SERVERS, KEY_MEMORY_DECAY_HALF_LIFE_DAYS,
    KEY_MEMORY_ENABLED, KEY_MEMORY_MAX_CONTENT_CHARS, KEY_MEMORY_RECALL_MAX_TOKENS,
    KEY_MEMORY_RECALL_TOP_K, KEY_MEMORY_WRITE_ENABLED, KEY_PROVIDER_ANTHROPIC_API_KEY,
    KEY_PROVIDER_ANTHROPIC_BASE_URL, KEY_PROVIDER_OPENAI_API_KEY, KEY_PROVIDER_OPENAI_BASE_URL,
    KEY_PROVIDER_PROTOCOL, KEY_SKILLS_ENABLED, KEY_SKILLS_MAX_TOKENS, KEY_SUBAGENT_ENABLED,
    KEY_SUBAGENT_MAX_CONCURRENT, KEY_SUBAGENT_MAX_DEPTH, KEY_SUBAGENT_MAX_MODEL_CALLS,
    KEY_SUBAGENT_MAX_WAIT_MS, KEY_TEAM_AUTO_CLAIM_TASKS, KEY_TEAM_ENABLED, KEY_TEAM_IDLE_POLL_MS,
    KEY_TEAM_MAX_MEMBERS, KEY_TEAM_MAX_MESSAGE_CHARS, KEY_TEAM_MAX_MODEL_CALLS,
    KEY_TEAM_PERMISSION_BUBBLING, KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS, KEY_TEAM_SHUTDOWN_GRACE_MS,
    KEY_TOOLS_BACKGROUND_MAX_CONCURRENT, KEY_TOOLS_BACKGROUND_MAX_OUTPUT_BYTES,
    KEY_TOOLS_BACKGROUND_MAX_WAIT_MS, KEY_TOOLS_COMMAND_PTY_COLS,
    KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES, KEY_TOOLS_COMMAND_PTY_ROWS, KEY_TOOLS_COMMAND_SHELL,
    KEY_TOOLS_COMMAND_SHELL_PATH, KEY_TOOLS_COMMAND_TIMEOUT_MS, KEY_TOOLS_MAX_FILE_READ_BYTES,
    KEY_TOOLS_MAX_LIST_ENTRIES, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, KEY_TOOLS_WEB_FETCH_MAX_BYTES,
    KEY_TOOLS_WEB_FETCH_MAX_CHARS, KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS,
    KEY_TOOLS_WEB_FETCH_TIMEOUT_MS, KEY_TOOLS_WEB_FETCH_USER_AGENT,
    KEY_TOOLS_WEB_SEARCH_AUTO_ORDER, KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY,
    KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY, KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_DUCKDUCKGO_BASE_URL, KEY_TOOLS_WEB_SEARCH_EXA_API_KEY,
    KEY_TOOLS_WEB_SEARCH_EXA_BASE_URL, KEY_TOOLS_WEB_SEARCH_FIRECRAWL_API_KEY,
    KEY_TOOLS_WEB_SEARCH_FIRECRAWL_BASE_URL, KEY_TOOLS_WEB_SEARCH_MAX_RESULTS,
    KEY_TOOLS_WEB_SEARCH_PERPLEXITY_API_KEY, KEY_TOOLS_WEB_SEARCH_PERPLEXITY_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_PROVIDER, KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY,
    KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL, KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
};
use crate::harness::background::BackgroundSettings;
use crate::harness::cron::CronSettings;
use crate::harness::mcp::McpServerConfig;
use crate::harness::memory::MemorySettings;
use crate::harness::provider::ProviderProtocol;
use crate::harness::settings::HarnessSettings;
use crate::harness::skills::SkillSettings;
use crate::harness::subagent::SubagentSettings;
use crate::harness::team::TeamSettings;
use crate::harness::terminal::TerminalShell;
use crate::harness::web::{
    WebSearchAutoSettings, WebSearchAutoStrategy, WebSearchProviderId, WebSearchProviderSettings,
    WebSearchSelection, WebSearchSettings,
};

use super::provider_resilience::resolve_provider_resilience;
use super::readers::{
    bool_value, invalid_value, optional_string, string_list_value, string_value, u16_value,
    u64_value, usize_value,
};
use super::types::{RuntimeConfig, RuntimeConfigError};

struct ProviderRuntime {
    protocol: ProviderProtocol,
    openai_base_url: String,
    anthropic_base_url: String,
    openai_credential_ref: Option<String>,
    anthropic_credential_ref: Option<String>,
}

struct FetchSettings {
    fetch_timeout_ms: u64,
    fetch_max_bytes: usize,
    fetch_max_chars: usize,
    fetch_max_redirects: u32,
    fetch_user_agent: String,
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
    settings.web_fetch_timeout_ms = fetch.fetch_timeout_ms;
    settings.web_fetch_max_bytes = fetch.fetch_max_bytes;
    settings.web_fetch_max_chars = fetch.fetch_max_chars;
    settings.web_fetch_max_redirects = fetch.fetch_max_redirects;
    settings.web_fetch_user_agent = fetch.fetch_user_agent;
    settings.web_search = resolve_web_search_settings(resolver, scope).await?;
    settings.validate()?;
    Ok(settings)
}

async fn resolve_base_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HarnessSettings, RuntimeConfigError> {
    let max_model_calls = u64_value(resolver, KEY_AGENT_MAX_MODEL_CALLS, scope).await?;
    let max_tool_calls = u64_value(resolver, KEY_AGENT_MAX_TOOL_CALLS, scope).await?;
    let shell_raw = string_value(resolver, KEY_TOOLS_COMMAND_SHELL, scope).await?;
    let command_shell = TerminalShell::parse(&shell_raw).ok_or_else(|| {
        invalid_value(
            KEY_TOOLS_COMMAND_SHELL,
            format!("不支持的终端 shell：{shell_raw}"),
        )
    })?;
    Ok(HarnessSettings {
        default_model: string_value(resolver, KEY_HARNESS_DEFAULT_MODEL, scope).await?,
        prompt_template: string_value(resolver, KEY_HARNESS_PROMPT_TEMPLATE, scope).await?,
        identity_prompt: string_value(resolver, KEY_HARNESS_IDENTITY_PROMPT, scope).await?,
        agent: AgentSettings {
            max_model_calls: u32::try_from(max_model_calls)
                .map_err(|_| invalid_value(KEY_AGENT_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?,
            max_tool_calls: u32::try_from(max_tool_calls)
                .map_err(|_| invalid_value(KEY_AGENT_MAX_TOOL_CALLS, "超出 u32 可表示范围"))?,
            max_total_tokens: u64_value(resolver, KEY_AGENT_MAX_TOTAL_TOKENS, scope).await?,
            max_output_tokens: u64_value(resolver, KEY_AGENT_MAX_OUTPUT_TOKENS, scope).await?,
            max_cost_micros: u64_value(resolver, KEY_AGENT_MAX_COST_MICROS, scope).await?,
            max_wall_time_ms: u64_value(resolver, KEY_AGENT_MAX_WALL_TIME_MS, scope).await?,
        },
        command_timeout_ms: u64_value(resolver, KEY_TOOLS_COMMAND_TIMEOUT_MS, scope).await?,
        command_pty_cols: u16_value(resolver, KEY_TOOLS_COMMAND_PTY_COLS, scope).await?,
        command_pty_rows: u16_value(resolver, KEY_TOOLS_COMMAND_PTY_ROWS, scope).await?,
        command_pty_max_capture_bytes: usize_value(
            resolver,
            KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES,
            scope,
        )
        .await?,
        command_shell,
        command_shell_path: optional_string(resolver, KEY_TOOLS_COMMAND_SHELL_PATH, scope).await?,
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
        prompt_cache_enabled: bool_value(resolver, KEY_HARNESS_PROMPT_CACHE_ENABLED, scope).await?,
        exact_token_counting: bool_value(resolver, KEY_HARNESS_EXACT_TOKEN_COUNTING, scope).await?,
        parallel_tool_calls: bool_value(resolver, KEY_HARNESS_PARALLEL_TOOL_CALLS, scope).await?,
        max_parallel_tool_calls: usize_value(resolver, KEY_HARNESS_MAX_PARALLEL_TOOL_CALLS, scope)
            .await?,
        background: BackgroundSettings {
            max_output_bytes: usize_value(resolver, KEY_TOOLS_BACKGROUND_MAX_OUTPUT_BYTES, scope)
                .await?,
            max_concurrent: usize_value(resolver, KEY_TOOLS_BACKGROUND_MAX_CONCURRENT, scope)
                .await?,
            max_wait_ms: u64_value(resolver, KEY_TOOLS_BACKGROUND_MAX_WAIT_MS, scope).await?,
        },
        subagent: SubagentSettings {
            enabled: bool_value(resolver, KEY_SUBAGENT_ENABLED, scope).await?,
            max_depth: u32::try_from(u64_value(resolver, KEY_SUBAGENT_MAX_DEPTH, scope).await?)
                .map_err(|_| invalid_value(KEY_SUBAGENT_MAX_DEPTH, "超出 u32 可表示范围"))?,
            max_concurrent: usize_value(resolver, KEY_SUBAGENT_MAX_CONCURRENT, scope).await?,
            max_model_calls: u32::try_from(
                u64_value(resolver, KEY_SUBAGENT_MAX_MODEL_CALLS, scope).await?,
            )
            .map_err(|_| invalid_value(KEY_SUBAGENT_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?,
            max_wait_ms: u64_value(resolver, KEY_SUBAGENT_MAX_WAIT_MS, scope).await?,
        },
        cron: CronSettings {
            enabled: bool_value(resolver, KEY_CRON_ENABLED, scope).await?,
            max_schedules: usize_value(resolver, KEY_CRON_MAX_SCHEDULES, scope).await?,
            max_concurrent: usize_value(resolver, KEY_CRON_MAX_CONCURRENT, scope).await?,
            max_age_days: u32::try_from(u64_value(resolver, KEY_CRON_MAX_AGE_DAYS, scope).await?)
                .map_err(|_| {
                invalid_value(KEY_CRON_MAX_AGE_DAYS, "超出 u32 可表示范围")
            })?,
            poll_interval_ms: u64_value(resolver, KEY_CRON_POLL_INTERVAL_MS, scope).await?,
            catch_up: bool_value(resolver, KEY_CRON_CATCH_UP, scope).await?,
        },
        team: TeamSettings {
            enabled: bool_value(resolver, KEY_TEAM_ENABLED, scope).await?,
            max_members: usize_value(resolver, KEY_TEAM_MAX_MEMBERS, scope).await?,
            max_model_calls: u32::try_from(
                u64_value(resolver, KEY_TEAM_MAX_MODEL_CALLS, scope).await?,
            )
            .map_err(|_| invalid_value(KEY_TEAM_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?,
            max_message_chars: usize_value(resolver, KEY_TEAM_MAX_MESSAGE_CHARS, scope).await?,
            permission_bubbling: bool_value(resolver, KEY_TEAM_PERMISSION_BUBBLING, scope).await?,
            shutdown_grace_ms: u64_value(resolver, KEY_TEAM_SHUTDOWN_GRACE_MS, scope).await?,
            plan_approval_timeout_ms: u64_value(resolver, KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS, scope)
                .await?,
            auto_claim_tasks: bool_value(resolver, KEY_TEAM_AUTO_CLAIM_TASKS, scope).await?,
            idle_poll_ms: u64_value(resolver, KEY_TEAM_IDLE_POLL_MS, scope).await?,
        },
        skills: SkillSettings {
            enabled: bool_value(resolver, KEY_SKILLS_ENABLED, scope).await?,
            max_tokens: u64_value(resolver, KEY_SKILLS_MAX_TOKENS, scope).await?,
        },
        memory: MemorySettings {
            enabled: bool_value(resolver, KEY_MEMORY_ENABLED, scope).await?,
            write_enabled: bool_value(resolver, KEY_MEMORY_WRITE_ENABLED, scope).await?,
            recall_top_k: usize_value(resolver, KEY_MEMORY_RECALL_TOP_K, scope).await?,
            recall_max_tokens: u64_value(resolver, KEY_MEMORY_RECALL_MAX_TOKENS, scope).await?,
            max_content_chars: usize_value(resolver, KEY_MEMORY_MAX_CONTENT_CHARS, scope).await?,
            decay_half_life_days: u32::try_from(
                u64_value(resolver, KEY_MEMORY_DECAY_HALF_LIFE_DAYS, scope).await?,
            )
            .map_err(|_| invalid_value(KEY_MEMORY_DECAY_HALF_LIFE_DAYS, "超出 u32 可表示范围"))?,
        },
        ..HarnessSettings::default()
    })
}

async fn resolve_fetch_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<FetchSettings, RuntimeConfigError> {
    let redirects = u64_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, scope).await?;
    Ok(FetchSettings {
        fetch_timeout_ms: u64_value(resolver, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS, scope).await?,
        fetch_max_bytes: usize_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_BYTES, scope).await?,
        fetch_max_chars: usize_value(resolver, KEY_TOOLS_WEB_FETCH_MAX_CHARS, scope).await?,
        fetch_max_redirects: u32::try_from(redirects)
            .map_err(|_| invalid_value(KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, "超出 u32 可表示范围"))?,
        fetch_user_agent: string_value(resolver, KEY_TOOLS_WEB_FETCH_USER_AGENT, scope).await?,
    })
}

async fn resolve_web_search_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<WebSearchSettings, RuntimeConfigError> {
    let provider_raw = string_value(resolver, KEY_TOOLS_WEB_SEARCH_PROVIDER, scope).await?;
    let provider = WebSearchSelection::parse(&provider_raw).ok_or_else(|| {
        invalid_value(
            KEY_TOOLS_WEB_SEARCH_PROVIDER,
            format!("不支持的搜索 provider：{provider_raw}"),
        )
    })?;
    let strategy_raw = string_value(resolver, KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY, scope).await?;
    let strategy = WebSearchAutoStrategy::parse(&strategy_raw).ok_or_else(|| {
        invalid_value(
            KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY,
            format!("不支持的 auto 策略：{strategy_raw}"),
        )
    })?;
    let order = resolve_auto_order(resolver, scope).await?;
    let duckduckgo = WebSearchProviderSettings {
        base_url: string_value(resolver, KEY_TOOLS_WEB_SEARCH_DUCKDUCKGO_BASE_URL, scope).await?,
        credential_ref: None,
    };
    let brave = provider_settings(
        resolver,
        scope,
        KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY,
    )
    .await?;
    let tavily = provider_settings(
        resolver,
        scope,
        KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY,
    )
    .await?;
    let exa = provider_settings(
        resolver,
        scope,
        KEY_TOOLS_WEB_SEARCH_EXA_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_EXA_API_KEY,
    )
    .await?;
    let firecrawl = provider_settings(
        resolver,
        scope,
        KEY_TOOLS_WEB_SEARCH_FIRECRAWL_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_FIRECRAWL_API_KEY,
    )
    .await?;
    let perplexity = provider_settings(
        resolver,
        scope,
        KEY_TOOLS_WEB_SEARCH_PERPLEXITY_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_PERPLEXITY_API_KEY,
    )
    .await?;
    Ok(WebSearchSettings {
        provider,
        timeout_ms: u64_value(resolver, KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS, scope).await?,
        max_results: usize_value(resolver, KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, scope).await?,
        auto: WebSearchAutoSettings { strategy, order },
        duckduckgo,
        brave,
        tavily,
        exa,
        firecrawl,
        perplexity,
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
