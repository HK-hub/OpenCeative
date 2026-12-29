//! HarnessSettings 基础字段解析：模型、Agent 预算、命令、上下文与各功能子配置。

use oc_agent::AgentSettings;

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_AGENT_MAX_COST_MICROS, KEY_AGENT_MAX_MODEL_CALLS,
    KEY_AGENT_MAX_OUTPUT_TOKENS, KEY_AGENT_MAX_TOOL_CALLS, KEY_AGENT_MAX_TOTAL_TOKENS,
    KEY_AGENT_MAX_WALL_TIME_MS, KEY_CRON_CATCH_UP, KEY_CRON_ENABLED, KEY_CRON_MAX_AGE_DAYS,
    KEY_CRON_MAX_CONCURRENT, KEY_CRON_MAX_SCHEDULES, KEY_CRON_POLL_INTERVAL_MS,
    KEY_HARNESS_AUTO_COMPACT, KEY_HARNESS_COMPACTION_MODEL, KEY_HARNESS_CONTEXT_WINDOW_TOKENS,
    KEY_HARNESS_DEFAULT_MODEL, KEY_HARNESS_EXACT_TOKEN_COUNTING, KEY_HARNESS_IDENTITY_PROMPT,
    KEY_HARNESS_KEEP_RECENT_TOKENS, KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS,
    KEY_HARNESS_MAX_PARALLEL_TOOL_CALLS, KEY_HARNESS_PARALLEL_TOOL_CALLS,
    KEY_HARNESS_PROMPT_CACHE_ENABLED, KEY_HARNESS_PROMPT_TEMPLATE, KEY_HARNESS_RESERVE_TOKENS,
    KEY_HARNESS_STOP_HOOK_BLOCK_CAP, KEY_HOOKS_COMMANDS, KEY_MCP_AUTO_REFRESH,
    KEY_MCP_MAX_LIST_PAGES, KEY_MCP_RESOURCE_MAX_BYTES, KEY_MEMORY_AUTO_EXTRACT_ENABLED,
    KEY_MEMORY_AUTO_EXTRACT_MAX_ITEMS, KEY_MEMORY_DECAY_HALF_LIFE_DAYS, KEY_MEMORY_ENABLED,
    KEY_MEMORY_MAX_CONTENT_CHARS, KEY_MEMORY_RECALL_MAX_TOKENS, KEY_MEMORY_RECALL_TOP_K,
    KEY_MEMORY_WRITE_ENABLED, KEY_OUTBOX_BATCH_SIZE, KEY_OUTBOX_ENABLED, KEY_OUTBOX_MAX_ATTEMPTS,
    KEY_OUTBOX_POLL_INTERVAL_MS, KEY_OUTBOX_RETRY_BASE_DELAY_MS, KEY_OUTBOX_RETRY_MAX_DELAY_MS,
    KEY_PERMISSION_APPROVAL_TTL_MS, KEY_PERMISSION_MODE, KEY_PERMISSION_RULES,
    KEY_RECOVERY_ENABLED, KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS, KEY_RECOVERY_FALLBACK_MODELS,
    KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS, KEY_RECOVERY_MAX_STREAM_RETRIES,
    KEY_RECOVERY_OVERLOAD_FALLBACK_THRESHOLD, KEY_RECOVERY_RETRY_BASE_DELAY_MS,
    KEY_RECOVERY_RETRY_MAX_DELAY_MS, KEY_RECOVERY_TOOL_FAILURE_THRESHOLD, KEY_SKILLS_ENABLED,
    KEY_SKILLS_MAX_TOKENS, KEY_SUBAGENT_ENABLED, KEY_SUBAGENT_MAX_CONCURRENT,
    KEY_SUBAGENT_MAX_DEPTH, KEY_SUBAGENT_MAX_MODEL_CALLS, KEY_SUBAGENT_MAX_WAIT_MS,
    KEY_TEAM_AUTO_CLAIM_TASKS, KEY_TEAM_ENABLED, KEY_TEAM_IDLE_POLL_MS, KEY_TEAM_MAX_MEMBERS,
    KEY_TEAM_MAX_MESSAGE_CHARS, KEY_TEAM_MAX_MODEL_CALLS, KEY_TEAM_PERMISSION_BUBBLING,
    KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS, KEY_TEAM_SHUTDOWN_GRACE_MS, KEY_TELEMETRY_OTEL_ENABLED,
    KEY_TELEMETRY_OTEL_ENDPOINT, KEY_TELEMETRY_OTEL_EXPORT_INTERVAL_MS,
    KEY_TELEMETRY_OTEL_EXPORT_TIMEOUT_MS, KEY_TELEMETRY_OTEL_GENAI_PROVIDER_NAME,
    KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT, KEY_TELEMETRY_OTEL_SERVICE_NAME,
    KEY_TOOLS_BACKGROUND_AUTO_DELIVER, KEY_TOOLS_BACKGROUND_MAX_CONCURRENT,
    KEY_TOOLS_BACKGROUND_MAX_OUTPUT_BYTES, KEY_TOOLS_BACKGROUND_MAX_WAIT_MS,
    KEY_TOOLS_COMMAND_PTY_COLS, KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES,
    KEY_TOOLS_COMMAND_PTY_ROWS, KEY_TOOLS_COMMAND_SHELL, KEY_TOOLS_COMMAND_SHELL_PATH,
    KEY_TOOLS_COMMAND_TIMEOUT_MS, KEY_TOOLS_MAX_FILE_READ_BYTES, KEY_TOOLS_MAX_LIST_ENTRIES,
    KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, KEY_WORKTREE_ENABLED,
};
use crate::harness::background::BackgroundSettings;
use crate::harness::cron::CronSettings;
use crate::harness::hooks::HooksSettings;
use crate::harness::mcp::McpSettings;
use crate::harness::memory::MemorySettings;
use crate::harness::outbox::OutboxSettings;
use crate::harness::policy::{PermissionMode, PermissionRuleConfig, PermissionSettings};
use crate::harness::recovery::RecoverySettings;
use crate::harness::settings::HarnessSettings;
use crate::harness::skills::SkillSettings;
use crate::harness::subagent::SubagentSettings;
use crate::harness::team::TeamSettings;
use crate::harness::telemetry::OtelSettings;
use crate::harness::terminal::TerminalShell;
use crate::harness::worktree::WorktreeSettings;
use crate::runtime_config::readers::{
    bool_value, invalid_value, optional_string, string_list_value, string_value, u16_value,
    u64_value, usize_value,
};
use crate::runtime_config::types::RuntimeConfigError;

struct CommandSettings {
    shell: TerminalShell,
    timeout_ms: u64,
    cols: u16,
    rows: u16,
    max_capture_bytes: usize,
    shell_path: Option<String>,
}

pub(super) async fn resolve_base_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HarnessSettings, RuntimeConfigError> {
    let command = resolve_command_settings(resolver, scope).await?;
    Ok(HarnessSettings {
        default_model: string_value(resolver, KEY_HARNESS_DEFAULT_MODEL, scope).await?,
        prompt_template: string_value(resolver, KEY_HARNESS_PROMPT_TEMPLATE, scope).await?,
        identity_prompt: string_value(resolver, KEY_HARNESS_IDENTITY_PROMPT, scope).await?,
        agent: resolve_agent_settings(resolver, scope).await?,
        command_timeout_ms: command.timeout_ms,
        command_pty_cols: command.cols,
        command_pty_rows: command.rows,
        command_pty_max_capture_bytes: command.max_capture_bytes,
        command_shell: command.shell,
        command_shell_path: command.shell_path,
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
        compaction_model: optional_string(resolver, KEY_HARNESS_COMPACTION_MODEL, scope).await?,
        prompt_cache_enabled: bool_value(resolver, KEY_HARNESS_PROMPT_CACHE_ENABLED, scope).await?,
        exact_token_counting: bool_value(resolver, KEY_HARNESS_EXACT_TOKEN_COUNTING, scope).await?,
        parallel_tool_calls: bool_value(resolver, KEY_HARNESS_PARALLEL_TOOL_CALLS, scope).await?,
        max_parallel_tool_calls: usize_value(resolver, KEY_HARNESS_MAX_PARALLEL_TOOL_CALLS, scope)
            .await?,
        stop_hook_block_cap: usize_value(resolver, KEY_HARNESS_STOP_HOOK_BLOCK_CAP, scope).await?,
        background: resolve_background_settings(resolver, scope).await?,
        subagent: resolve_subagent_settings(resolver, scope).await?,
        cron: resolve_cron_settings(resolver, scope).await?,
        team: resolve_team_settings(resolver, scope).await?,
        worktree: resolve_worktree_settings(resolver, scope).await?,
        mcp: resolve_mcp_settings(resolver, scope).await?,
        outbox: resolve_outbox_settings(resolver, scope).await?,
        recovery: resolve_recovery_settings(resolver, scope).await?,
        telemetry: resolve_telemetry_settings(resolver, scope).await?,
        skills: resolve_skills_settings(resolver, scope).await?,
        memory: resolve_memory_settings(resolver, scope).await?,
        permission: resolve_permission_settings(resolver, scope).await?,
        hooks: resolve_hooks_settings(resolver, scope).await?,
        ..HarnessSettings::default()
    })
}

async fn resolve_hooks_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HooksSettings, RuntimeConfigError> {
    let resolved = resolver
        .resolve(KEY_HOOKS_COMMANDS, scope)
        .await
        .map_err(RuntimeConfigError::Config)?;
    let settings: HooksSettings = serde_json::from_value(resolved.value).map_err(|error| {
        invalid_value(KEY_HOOKS_COMMANDS, format!("解析 Hook 配置失败：{error}"))
    })?;
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_HOOKS_COMMANDS, error))?;
    Ok(settings)
}

async fn resolve_permission_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<PermissionSettings, RuntimeConfigError> {
    let mode_raw = string_value(resolver, KEY_PERMISSION_MODE, scope).await?;
    let mode = PermissionMode::parse(&mode_raw).ok_or_else(|| {
        invalid_value(KEY_PERMISSION_MODE, format!("不支持的权限模式：{mode_raw}"))
    })?;
    let resolved = resolver
        .resolve(KEY_PERMISSION_RULES, scope)
        .await
        .map_err(RuntimeConfigError::Config)?;
    let rules: Vec<PermissionRuleConfig> =
        serde_json::from_value(resolved.value).map_err(|error| {
            invalid_value(KEY_PERMISSION_RULES, format!("解析权限规则失败：{error}"))
        })?;
    let approval_ttl_ms = u64_value(resolver, KEY_PERMISSION_APPROVAL_TTL_MS, scope).await?;
    let settings = PermissionSettings {
        mode,
        rules,
        approval_ttl_ms,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_PERMISSION_RULES, error.to_string()))?;
    Ok(settings)
}

async fn resolve_outbox_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<OutboxSettings, RuntimeConfigError> {
    Ok(OutboxSettings {
        enabled: bool_value(resolver, KEY_OUTBOX_ENABLED, scope).await?,
        poll_interval_ms: u64_value(resolver, KEY_OUTBOX_POLL_INTERVAL_MS, scope).await?,
        batch_size: usize_value(resolver, KEY_OUTBOX_BATCH_SIZE, scope).await?,
        max_attempts: usize_value(resolver, KEY_OUTBOX_MAX_ATTEMPTS, scope).await?,
        retry_base_delay_ms: u64_value(resolver, KEY_OUTBOX_RETRY_BASE_DELAY_MS, scope).await?,
        retry_max_delay_ms: u64_value(resolver, KEY_OUTBOX_RETRY_MAX_DELAY_MS, scope).await?,
    })
}

async fn resolve_recovery_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<RecoverySettings, RuntimeConfigError> {
    let fallback_models = string_list_value(resolver, KEY_RECOVERY_FALLBACK_MODELS, scope)
        .await?
        .into_iter()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect();
    Ok(RecoverySettings {
        enabled: bool_value(resolver, KEY_RECOVERY_ENABLED, scope).await?,
        escalated_max_output_tokens: u64_value(
            resolver,
            KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS,
            scope,
        )
        .await?,
        max_output_continuations: u32::try_from(
            u64_value(resolver, KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS, scope).await?,
        )
        .map_err(|_| invalid_value(KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS, "超出 u32 可表示范围"))?,
        overload_fallback_threshold: u32::try_from(
            u64_value(resolver, KEY_RECOVERY_OVERLOAD_FALLBACK_THRESHOLD, scope).await?,
        )
        .map_err(|_| {
            invalid_value(
                KEY_RECOVERY_OVERLOAD_FALLBACK_THRESHOLD,
                "超出 u32 可表示范围",
            )
        })?,
        fallback_models,
        tool_failure_threshold: u32::try_from(
            u64_value(resolver, KEY_RECOVERY_TOOL_FAILURE_THRESHOLD, scope).await?,
        )
        .map_err(|_| invalid_value(KEY_RECOVERY_TOOL_FAILURE_THRESHOLD, "超出 u32 可表示范围"))?,
        max_stream_retries: u32::try_from(
            u64_value(resolver, KEY_RECOVERY_MAX_STREAM_RETRIES, scope).await?,
        )
        .map_err(|_| invalid_value(KEY_RECOVERY_MAX_STREAM_RETRIES, "超出 u32 可表示范围"))?,
        retry_base_delay_ms: u64_value(resolver, KEY_RECOVERY_RETRY_BASE_DELAY_MS, scope).await?,
        retry_max_delay_ms: u64_value(resolver, KEY_RECOVERY_RETRY_MAX_DELAY_MS, scope).await?,
    })
}

async fn resolve_command_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<CommandSettings, RuntimeConfigError> {
    let shell_raw = string_value(resolver, KEY_TOOLS_COMMAND_SHELL, scope).await?;
    let shell = TerminalShell::parse(&shell_raw).ok_or_else(|| {
        invalid_value(
            KEY_TOOLS_COMMAND_SHELL,
            format!("不支持的终端 shell：{shell_raw}"),
        )
    })?;
    Ok(CommandSettings {
        shell,
        timeout_ms: u64_value(resolver, KEY_TOOLS_COMMAND_TIMEOUT_MS, scope).await?,
        cols: u16_value(resolver, KEY_TOOLS_COMMAND_PTY_COLS, scope).await?,
        rows: u16_value(resolver, KEY_TOOLS_COMMAND_PTY_ROWS, scope).await?,
        max_capture_bytes: usize_value(resolver, KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES, scope)
            .await?,
        shell_path: optional_string(resolver, KEY_TOOLS_COMMAND_SHELL_PATH, scope).await?,
    })
}

async fn resolve_agent_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<AgentSettings, RuntimeConfigError> {
    let max_model_calls = u64_value(resolver, KEY_AGENT_MAX_MODEL_CALLS, scope).await?;
    let max_tool_calls = u64_value(resolver, KEY_AGENT_MAX_TOOL_CALLS, scope).await?;
    Ok(AgentSettings {
        max_model_calls: u32::try_from(max_model_calls)
            .map_err(|_| invalid_value(KEY_AGENT_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?,
        max_tool_calls: u32::try_from(max_tool_calls)
            .map_err(|_| invalid_value(KEY_AGENT_MAX_TOOL_CALLS, "超出 u32 可表示范围"))?,
        max_total_tokens: u64_value(resolver, KEY_AGENT_MAX_TOTAL_TOKENS, scope).await?,
        max_output_tokens: u64_value(resolver, KEY_AGENT_MAX_OUTPUT_TOKENS, scope).await?,
        max_cost_micros: u64_value(resolver, KEY_AGENT_MAX_COST_MICROS, scope).await?,
        max_wall_time_ms: u64_value(resolver, KEY_AGENT_MAX_WALL_TIME_MS, scope).await?,
    })
}

async fn resolve_background_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<BackgroundSettings, RuntimeConfigError> {
    Ok(BackgroundSettings {
        max_output_bytes: usize_value(resolver, KEY_TOOLS_BACKGROUND_MAX_OUTPUT_BYTES, scope)
            .await?,
        max_concurrent: usize_value(resolver, KEY_TOOLS_BACKGROUND_MAX_CONCURRENT, scope).await?,
        max_wait_ms: u64_value(resolver, KEY_TOOLS_BACKGROUND_MAX_WAIT_MS, scope).await?,
        auto_deliver: bool_value(resolver, KEY_TOOLS_BACKGROUND_AUTO_DELIVER, scope).await?,
    })
}

async fn resolve_subagent_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SubagentSettings, RuntimeConfigError> {
    Ok(SubagentSettings {
        enabled: bool_value(resolver, KEY_SUBAGENT_ENABLED, scope).await?,
        max_depth: u32::try_from(u64_value(resolver, KEY_SUBAGENT_MAX_DEPTH, scope).await?)
            .map_err(|_| invalid_value(KEY_SUBAGENT_MAX_DEPTH, "超出 u32 可表示范围"))?,
        max_concurrent: usize_value(resolver, KEY_SUBAGENT_MAX_CONCURRENT, scope).await?,
        max_model_calls: u32::try_from(
            u64_value(resolver, KEY_SUBAGENT_MAX_MODEL_CALLS, scope).await?,
        )
        .map_err(|_| invalid_value(KEY_SUBAGENT_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?,
        max_wait_ms: u64_value(resolver, KEY_SUBAGENT_MAX_WAIT_MS, scope).await?,
    })
}

async fn resolve_cron_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<CronSettings, RuntimeConfigError> {
    Ok(CronSettings {
        enabled: bool_value(resolver, KEY_CRON_ENABLED, scope).await?,
        max_schedules: usize_value(resolver, KEY_CRON_MAX_SCHEDULES, scope).await?,
        max_concurrent: usize_value(resolver, KEY_CRON_MAX_CONCURRENT, scope).await?,
        max_age_days: u32::try_from(u64_value(resolver, KEY_CRON_MAX_AGE_DAYS, scope).await?)
            .map_err(|_| invalid_value(KEY_CRON_MAX_AGE_DAYS, "超出 u32 可表示范围"))?,
        poll_interval_ms: u64_value(resolver, KEY_CRON_POLL_INTERVAL_MS, scope).await?,
        catch_up: bool_value(resolver, KEY_CRON_CATCH_UP, scope).await?,
    })
}

async fn resolve_team_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<TeamSettings, RuntimeConfigError> {
    Ok(TeamSettings {
        enabled: bool_value(resolver, KEY_TEAM_ENABLED, scope).await?,
        max_members: usize_value(resolver, KEY_TEAM_MAX_MEMBERS, scope).await?,
        max_model_calls: u32::try_from(u64_value(resolver, KEY_TEAM_MAX_MODEL_CALLS, scope).await?)
            .map_err(|_| invalid_value(KEY_TEAM_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?,
        max_message_chars: usize_value(resolver, KEY_TEAM_MAX_MESSAGE_CHARS, scope).await?,
        permission_bubbling: bool_value(resolver, KEY_TEAM_PERMISSION_BUBBLING, scope).await?,
        shutdown_grace_ms: u64_value(resolver, KEY_TEAM_SHUTDOWN_GRACE_MS, scope).await?,
        plan_approval_timeout_ms: u64_value(resolver, KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS, scope)
            .await?,
        auto_claim_tasks: bool_value(resolver, KEY_TEAM_AUTO_CLAIM_TASKS, scope).await?,
        idle_poll_ms: u64_value(resolver, KEY_TEAM_IDLE_POLL_MS, scope).await?,
    })
}

async fn resolve_worktree_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<WorktreeSettings, RuntimeConfigError> {
    Ok(WorktreeSettings {
        enabled: bool_value(resolver, KEY_WORKTREE_ENABLED, scope).await?,
    })
}

async fn resolve_mcp_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<McpSettings, RuntimeConfigError> {
    Ok(McpSettings {
        auto_refresh: bool_value(resolver, KEY_MCP_AUTO_REFRESH, scope).await?,
        max_list_pages: usize_value(resolver, KEY_MCP_MAX_LIST_PAGES, scope).await?,
        resource_max_bytes: usize_value(resolver, KEY_MCP_RESOURCE_MAX_BYTES, scope).await?,
    })
}

async fn resolve_skills_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SkillSettings, RuntimeConfigError> {
    Ok(SkillSettings {
        enabled: bool_value(resolver, KEY_SKILLS_ENABLED, scope).await?,
        max_tokens: u64_value(resolver, KEY_SKILLS_MAX_TOKENS, scope).await?,
    })
}

async fn resolve_memory_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<MemorySettings, RuntimeConfigError> {
    Ok(MemorySettings {
        enabled: bool_value(resolver, KEY_MEMORY_ENABLED, scope).await?,
        write_enabled: bool_value(resolver, KEY_MEMORY_WRITE_ENABLED, scope).await?,
        recall_top_k: usize_value(resolver, KEY_MEMORY_RECALL_TOP_K, scope).await?,
        recall_max_tokens: u64_value(resolver, KEY_MEMORY_RECALL_MAX_TOKENS, scope).await?,
        max_content_chars: usize_value(resolver, KEY_MEMORY_MAX_CONTENT_CHARS, scope).await?,
        decay_half_life_days: u32::try_from(
            u64_value(resolver, KEY_MEMORY_DECAY_HALF_LIFE_DAYS, scope).await?,
        )
        .map_err(|_| invalid_value(KEY_MEMORY_DECAY_HALF_LIFE_DAYS, "超出 u32 可表示范围"))?,
        auto_extract_enabled: bool_value(resolver, KEY_MEMORY_AUTO_EXTRACT_ENABLED, scope).await?,
        auto_extract_max_items: usize_value(resolver, KEY_MEMORY_AUTO_EXTRACT_MAX_ITEMS, scope)
            .await?,
    })
}

async fn resolve_telemetry_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<OtelSettings, RuntimeConfigError> {
    let sample_ratio_percent =
        u64_value(resolver, KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT, scope).await?;
    Ok(OtelSettings {
        enabled: bool_value(resolver, KEY_TELEMETRY_OTEL_ENABLED, scope).await?,
        endpoint: string_value(resolver, KEY_TELEMETRY_OTEL_ENDPOINT, scope).await?,
        service_name: string_value(resolver, KEY_TELEMETRY_OTEL_SERVICE_NAME, scope).await?,
        genai_provider_name: string_value(resolver, KEY_TELEMETRY_OTEL_GENAI_PROVIDER_NAME, scope)
            .await?,
        sample_ratio_percent: u8::try_from(sample_ratio_percent).map_err(|_| {
            invalid_value(
                KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT,
                "超出 u8 可表示范围",
            )
        })?,
        export_timeout_ms: u64_value(resolver, KEY_TELEMETRY_OTEL_EXPORT_TIMEOUT_MS, scope).await?,
        export_interval_ms: u64_value(resolver, KEY_TELEMETRY_OTEL_EXPORT_INTERVAL_MS, scope)
            .await?,
    })
}
