//! HarnessSettings 基础字段解析：模型、Agent 预算、命令、上下文与各功能子配置。

use oc_agent::AgentSettings;

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_AGENT_MAX_COST_MICROS, KEY_AGENT_MAX_MODEL_CALLS,
    KEY_AGENT_MAX_OUTPUT_TOKENS, KEY_AGENT_MAX_TOOL_CALLS, KEY_AGENT_MAX_TOTAL_TOKENS,
    KEY_AGENT_MAX_WALL_TIME_MS, KEY_CRON_CATCH_UP, KEY_CRON_ENABLED, KEY_CRON_MAX_AGE_DAYS,
    KEY_CRON_MAX_CONCURRENT, KEY_CRON_MAX_SCHEDULES, KEY_CRON_POLL_INTERVAL_MS,
    KEY_CRON_UNATTENDED_APPROVAL, KEY_GOAL_AUTO_CONTINUE, KEY_GOAL_BLOCKED_AFTER_TURNS,
    KEY_GOAL_ENABLED, KEY_GOAL_MAX_ACTIVE_TIME_MS, KEY_GOAL_MAX_OBJECTIVE_CHARS,
    KEY_GOAL_MAX_REQUESTS, KEY_GOAL_MAX_TURNS, KEY_GOAL_NO_PROGRESS_TURNS,
    KEY_HARNESS_AUTO_COMPACT, KEY_HARNESS_BACKGROUND_COMPACTION, KEY_HARNESS_COMPACTION_MODEL,
    KEY_HARNESS_CONTEXT_WINDOW_TOKENS, KEY_HARNESS_DEFAULT_MODEL, KEY_HARNESS_EXACT_TOKEN_COUNTING,
    KEY_HARNESS_IDENTITY_PROMPT, KEY_HARNESS_KEEP_RECENT_TOKENS,
    KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS, KEY_HARNESS_MAX_PARALLEL_TOOL_CALLS,
    KEY_HARNESS_PARALLEL_TOOL_CALLS, KEY_HARNESS_PROMPT_CACHE_ENABLED, KEY_HARNESS_PROMPT_TEMPLATE,
    KEY_HARNESS_REASONING_EFFORT, KEY_HARNESS_RESERVE_TOKENS, KEY_HARNESS_STOP_HOOK_BLOCK_CAP,
    KEY_HARNESS_TOOL_RESULT_KEEP_RECENT, KEY_HARNESS_TOOL_RESULT_PRUNE_CHARS, KEY_MCP_AUTO_REFRESH,
    KEY_MCP_ELICITATION_TIMEOUT_MS, KEY_MCP_MAX_LIST_PAGES, KEY_MCP_RESOURCE_MAX_BYTES,
    KEY_MCP_RESTART_BASE_MS, KEY_MCP_RESTART_MAX_MS, KEY_MEMORY_AUTO_EXTRACT_ENABLED,
    KEY_MEMORY_AUTO_EXTRACT_MAX_ITEMS, KEY_MEMORY_DECAY_HALF_LIFE_DAYS, KEY_MEMORY_ENABLED,
    KEY_MEMORY_MAX_CONTENT_CHARS, KEY_MEMORY_RECALL_MAX_TOKENS, KEY_MEMORY_RECALL_TOP_K,
    KEY_MEMORY_WRITE_ENABLED, KEY_OUTBOX_BATCH_SIZE, KEY_OUTBOX_ENABLED, KEY_OUTBOX_MAX_ATTEMPTS,
    KEY_OUTBOX_POLL_INTERVAL_MS, KEY_OUTBOX_RETRY_BASE_DELAY_MS, KEY_OUTBOX_RETRY_MAX_DELAY_MS,
    KEY_PERMISSION_APPROVAL_TTL_MS, KEY_PERMISSION_MODE, KEY_PERMISSION_RULES,
    KEY_RECOVERY_ENABLED, KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS, KEY_RECOVERY_FALLBACK_MODELS,
    KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS, KEY_RECOVERY_MAX_STREAM_RETRIES,
    KEY_RECOVERY_OVERLOAD_FALLBACK_THRESHOLD, KEY_RECOVERY_RETRY_BASE_DELAY_MS,
    KEY_RECOVERY_RETRY_MAX_DELAY_MS, KEY_RECOVERY_TOOL_FAILURE_THRESHOLD, KEY_SHELL_ENABLED,
    KEY_SHELL_MAX_COMMAND_CHARS, KEY_SHELL_MAX_CONCURRENT_PER_SESSION, KEY_SIDE_QUESTION_ENABLED,
    KEY_SIDE_QUESTION_MAX_OUTPUT_TOKENS, KEY_SIDE_QUESTION_MAX_QUESTION_CHARS,
    KEY_SIDECAR_HANDSHAKE_TIMEOUT_MS, KEY_SIDECAR_MAX_RESTARTS, KEY_SIDECAR_REQUEST_TIMEOUT_MS,
    KEY_SIDECAR_RESTART_BACKOFF_MS, KEY_TEAM_AUTO_CLAIM_TASKS, KEY_TEAM_ENABLED,
    KEY_TEAM_IDLE_POLL_MS, KEY_TEAM_MAX_MEMBERS, KEY_TEAM_MAX_MESSAGE_CHARS,
    KEY_TEAM_MAX_MODEL_CALLS, KEY_TEAM_PERMISSION_BUBBLING, KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS,
    KEY_TEAM_SHUTDOWN_GRACE_MS, KEY_TOOLS_MAX_FILE_READ_BYTES, KEY_TOOLS_MAX_LIST_ENTRIES,
    KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, KEY_WORKTREE_ENABLED, KEY_WORKTREE_GH_TIMEOUT_MS,
    KEY_WORKTREE_GIT_TIMEOUT_MS,
};
use crate::harness::cron::{CronSettings, UnattendedApproval};
use crate::harness::goal::GoalSettings;
use crate::harness::mcp::McpSettings;
use crate::harness::memory::MemorySettings;
use crate::harness::outbox::OutboxSettings;
use crate::harness::policy::{PermissionMode, PermissionRuleConfig, PermissionSettings};
use crate::harness::recovery::RecoverySettings;
use crate::harness::settings::HarnessSettings;
use crate::harness::shell::ShellSettings;
use crate::harness::side_question::SideQuestionSettings;
use crate::harness::sidecar::SidecarSettings;
use crate::harness::team::TeamSettings;
use crate::harness::worktree::WorktreeSettings;
use crate::runtime_config::readers::{
    bool_value, invalid_value, optional_string, string_list_value, string_value, u64_value,
    usize_value,
};

use super::telemetry_settings::{resolve_lease_settings, resolve_telemetry_settings};
use crate::runtime_config::types::RuntimeConfigError;

use super::extensions::{
    resolve_hooks_settings, resolve_instructions_settings, resolve_todo_settings,
};
use super::prompt_input::resolve_prompt_input_settings;
use super::prompt_settings::{resolve_prompt_settings, resolve_question_settings};
use super::session_settings::{resolve_checkpoint_settings, resolve_inbox_settings};
use super::tooling_settings::{
    resolve_background_settings, resolve_command_settings, resolve_skills_settings,
    resolve_subagent_settings, resolve_tool_search_settings,
};

pub(super) async fn resolve_base_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HarnessSettings, RuntimeConfigError> {
    let mut settings = HarnessSettings::default();
    apply_prompt_settings(&mut settings, resolver, scope).await?;
    apply_command_settings(&mut settings, resolver, scope).await?;
    apply_compaction_settings(&mut settings, resolver, scope).await?;
    apply_feature_settings(&mut settings, resolver, scope).await?;
    Ok(settings)
}

async fn apply_prompt_settings(
    settings: &mut HarnessSettings,
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<(), RuntimeConfigError> {
    settings.default_model = string_value(resolver, KEY_HARNESS_DEFAULT_MODEL, scope).await?;
    settings.prompt_template = string_value(resolver, KEY_HARNESS_PROMPT_TEMPLATE, scope).await?;
    settings.identity_prompt = string_value(resolver, KEY_HARNESS_IDENTITY_PROMPT, scope).await?;
    settings.agent = resolve_agent_settings(resolver, scope).await?;
    settings.prompts = resolve_prompt_settings(resolver, scope).await?;
    settings.prompt_input = resolve_prompt_input_settings(resolver, scope).await?;
    settings.question = resolve_question_settings(resolver, scope).await?;
    Ok(())
}

async fn apply_command_settings(
    settings: &mut HarnessSettings,
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<(), RuntimeConfigError> {
    let command = resolve_command_settings(resolver, scope).await?;
    settings.command_timeout_ms = command.timeout_ms;
    settings.command_pty_cols = command.cols;
    settings.command_pty_rows = command.rows;
    settings.command_pty_max_capture_bytes = command.max_capture_bytes;
    settings.command_shell = command.shell;
    settings.command_shell_path = command.shell_path;
    settings.max_file_read_bytes =
        usize_value(resolver, KEY_TOOLS_MAX_FILE_READ_BYTES, scope).await?;
    settings.max_tool_output_chars =
        usize_value(resolver, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, scope).await?;
    settings.max_list_entries = usize_value(resolver, KEY_TOOLS_MAX_LIST_ENTRIES, scope).await?;
    Ok(())
}

async fn apply_compaction_settings(
    settings: &mut HarnessSettings,
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<(), RuntimeConfigError> {
    settings.auto_compact = bool_value(resolver, KEY_HARNESS_AUTO_COMPACT, scope).await?;
    settings.background_compaction =
        bool_value(resolver, KEY_HARNESS_BACKGROUND_COMPACTION, scope).await?;
    settings.context_window_tokens =
        u64_value(resolver, KEY_HARNESS_CONTEXT_WINDOW_TOKENS, scope).await?;
    settings.reserve_tokens = u64_value(resolver, KEY_HARNESS_RESERVE_TOKENS, scope).await?;
    settings.keep_recent_tokens =
        u64_value(resolver, KEY_HARNESS_KEEP_RECENT_TOKENS, scope).await?;
    settings.max_compaction_input_chars =
        usize_value(resolver, KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS, scope).await?;
    settings.compaction_model =
        optional_string(resolver, KEY_HARNESS_COMPACTION_MODEL, scope).await?;
    settings.tool_result_keep_recent =
        usize_value(resolver, KEY_HARNESS_TOOL_RESULT_KEEP_RECENT, scope).await?;
    settings.tool_result_prune_chars =
        usize_value(resolver, KEY_HARNESS_TOOL_RESULT_PRUNE_CHARS, scope).await?;
    settings.prompt_cache_enabled =
        bool_value(resolver, KEY_HARNESS_PROMPT_CACHE_ENABLED, scope).await?;
    settings.exact_token_counting =
        bool_value(resolver, KEY_HARNESS_EXACT_TOKEN_COUNTING, scope).await?;
    settings.reasoning_effort =
        optional_string(resolver, KEY_HARNESS_REASONING_EFFORT, scope).await?;
    settings.parallel_tool_calls =
        bool_value(resolver, KEY_HARNESS_PARALLEL_TOOL_CALLS, scope).await?;
    settings.max_parallel_tool_calls =
        usize_value(resolver, KEY_HARNESS_MAX_PARALLEL_TOOL_CALLS, scope).await?;
    settings.stop_hook_block_cap =
        usize_value(resolver, KEY_HARNESS_STOP_HOOK_BLOCK_CAP, scope).await?;
    Ok(())
}

async fn apply_feature_settings(
    settings: &mut HarnessSettings,
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<(), RuntimeConfigError> {
    settings.background = resolve_background_settings(resolver, scope).await?;
    settings.subagent = resolve_subagent_settings(resolver, scope).await?;
    settings.cron = resolve_cron_settings(resolver, scope).await?;
    settings.sidecar = resolve_sidecar_settings(resolver, scope).await?;
    settings.team = resolve_team_settings(resolver, scope).await?;
    settings.worktree = resolve_worktree_settings(resolver, scope).await?;
    settings.mcp = resolve_mcp_settings(resolver, scope).await?;
    settings.outbox = resolve_outbox_settings(resolver, scope).await?;
    settings.recovery = resolve_recovery_settings(resolver, scope).await?;
    settings.telemetry = resolve_telemetry_settings(resolver, scope).await?;
    settings.skills = resolve_skills_settings(resolver, scope).await?;
    settings.memory = resolve_memory_settings(resolver, scope).await?;
    settings.permission = resolve_permission_settings(resolver, scope).await?;
    settings.hooks = resolve_hooks_settings(resolver, scope).await?;
    settings.instructions = resolve_instructions_settings(resolver, scope).await?;
    settings.todo = resolve_todo_settings(resolver, scope).await?;
    settings.tool_search = resolve_tool_search_settings(resolver, scope).await?;
    settings.goal = resolve_goal_settings(resolver, scope).await?;
    settings.shell = resolve_shell_settings(resolver, scope).await?;
    settings.side_question = resolve_side_question_settings(resolver, scope).await?;
    settings.lease = resolve_lease_settings(resolver, scope).await?;
    settings.checkpoint = resolve_checkpoint_settings(resolver, scope).await?;
    settings.inbox = resolve_inbox_settings(resolver, scope).await?;
    Ok(())
}

async fn resolve_shell_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<ShellSettings, RuntimeConfigError> {
    let settings = ShellSettings {
        enabled: bool_value(resolver, KEY_SHELL_ENABLED, scope).await?,
        max_command_chars: usize_value(resolver, KEY_SHELL_MAX_COMMAND_CHARS, scope).await?,
        max_concurrent_per_session: u32::try_from(
            u64_value(resolver, KEY_SHELL_MAX_CONCURRENT_PER_SESSION, scope).await?,
        )
        .map_err(|_| invalid_value(KEY_SHELL_MAX_CONCURRENT_PER_SESSION, "超出 u32 可表示范围"))?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_SHELL_MAX_COMMAND_CHARS, error.to_string()))?;
    Ok(settings)
}

async fn resolve_side_question_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SideQuestionSettings, RuntimeConfigError> {
    let settings = SideQuestionSettings {
        enabled: bool_value(resolver, KEY_SIDE_QUESTION_ENABLED, scope).await?,
        max_question_chars: usize_value(resolver, KEY_SIDE_QUESTION_MAX_QUESTION_CHARS, scope)
            .await?,
        max_output_tokens: u64_value(resolver, KEY_SIDE_QUESTION_MAX_OUTPUT_TOKENS, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_SIDE_QUESTION_MAX_QUESTION_CHARS, error.to_string()))?;
    Ok(settings)
}

async fn resolve_goal_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<GoalSettings, RuntimeConfigError> {
    let max_turns = u32::try_from(u64_value(resolver, KEY_GOAL_MAX_TURNS, scope).await?)
        .map_err(|_| invalid_value(KEY_GOAL_MAX_TURNS, "超出 u32 可表示范围"))?;
    let blocked_after_turns =
        u32::try_from(u64_value(resolver, KEY_GOAL_BLOCKED_AFTER_TURNS, scope).await?)
            .map_err(|_| invalid_value(KEY_GOAL_BLOCKED_AFTER_TURNS, "超出 u32 可表示范围"))?;
    let no_progress_turns =
        u32::try_from(u64_value(resolver, KEY_GOAL_NO_PROGRESS_TURNS, scope).await?)
            .map_err(|_| invalid_value(KEY_GOAL_NO_PROGRESS_TURNS, "超出 u32 可表示范围"))?;
    let settings = GoalSettings {
        enabled: bool_value(resolver, KEY_GOAL_ENABLED, scope).await?,
        auto_continue: bool_value(resolver, KEY_GOAL_AUTO_CONTINUE, scope).await?,
        max_turns,
        max_objective_chars: usize_value(resolver, KEY_GOAL_MAX_OBJECTIVE_CHARS, scope).await?,
        blocked_after_turns,
        no_progress_turns,
        max_requests: u64_value(resolver, KEY_GOAL_MAX_REQUESTS, scope).await?,
        max_active_time_ms: u64_value(resolver, KEY_GOAL_MAX_ACTIVE_TIME_MS, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_GOAL_MAX_TURNS, error.to_string()))?;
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

async fn resolve_cron_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<CronSettings, RuntimeConfigError> {
    let unattended_raw = string_value(resolver, KEY_CRON_UNATTENDED_APPROVAL, scope).await?;
    let unattended_approval = UnattendedApproval::parse(&unattended_raw).ok_or_else(|| {
        invalid_value(
            KEY_CRON_UNATTENDED_APPROVAL,
            "必须是 inherit/deny/allow 之一",
        )
    })?;
    Ok(CronSettings {
        enabled: bool_value(resolver, KEY_CRON_ENABLED, scope).await?,
        max_schedules: usize_value(resolver, KEY_CRON_MAX_SCHEDULES, scope).await?,
        max_concurrent: usize_value(resolver, KEY_CRON_MAX_CONCURRENT, scope).await?,
        max_age_days: u32::try_from(u64_value(resolver, KEY_CRON_MAX_AGE_DAYS, scope).await?)
            .map_err(|_| invalid_value(KEY_CRON_MAX_AGE_DAYS, "超出 u32 可表示范围"))?,
        poll_interval_ms: u64_value(resolver, KEY_CRON_POLL_INTERVAL_MS, scope).await?,
        catch_up: bool_value(resolver, KEY_CRON_CATCH_UP, scope).await?,
        unattended_approval,
    })
}

async fn resolve_sidecar_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SidecarSettings, RuntimeConfigError> {
    Ok(SidecarSettings {
        handshake_timeout_ms: u64_value(resolver, KEY_SIDECAR_HANDSHAKE_TIMEOUT_MS, scope).await?,
        request_timeout_ms: u64_value(resolver, KEY_SIDECAR_REQUEST_TIMEOUT_MS, scope).await?,
        max_restarts: u32::try_from(u64_value(resolver, KEY_SIDECAR_MAX_RESTARTS, scope).await?)
            .map_err(|_| invalid_value(KEY_SIDECAR_MAX_RESTARTS, "超出 u32 可表示范围"))?,
        restart_backoff_ms: u64_value(resolver, KEY_SIDECAR_RESTART_BACKOFF_MS, scope).await?,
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
    let settings = WorktreeSettings {
        enabled: bool_value(resolver, KEY_WORKTREE_ENABLED, scope).await?,
        git_timeout_ms: u64_value(resolver, KEY_WORKTREE_GIT_TIMEOUT_MS, scope).await?,
        gh_timeout_ms: u64_value(resolver, KEY_WORKTREE_GH_TIMEOUT_MS, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_WORKTREE_GIT_TIMEOUT_MS, error))?;
    Ok(settings)
}

async fn resolve_mcp_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<McpSettings, RuntimeConfigError> {
    Ok(McpSettings {
        auto_refresh: bool_value(resolver, KEY_MCP_AUTO_REFRESH, scope).await?,
        max_list_pages: usize_value(resolver, KEY_MCP_MAX_LIST_PAGES, scope).await?,
        resource_max_bytes: usize_value(resolver, KEY_MCP_RESOURCE_MAX_BYTES, scope).await?,
        elicitation_timeout_ms: u64_value(resolver, KEY_MCP_ELICITATION_TIMEOUT_MS, scope).await?,
        restart_base_ms: u64_value(resolver, KEY_MCP_RESTART_BASE_MS, scope).await?,
        restart_max_ms: u64_value(resolver, KEY_MCP_RESTART_MAX_MS, scope).await?,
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
