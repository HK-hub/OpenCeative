//! 工具运行时配置解析：命令/PTY、后台任务、子代理与 Skill 预算。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_SKILLS_ENABLED, KEY_SKILLS_MAX_TOKENS,
    KEY_SKILLS_SEARCH_DEFAULT_LIMIT, KEY_SKILLS_SEARCH_ENABLED, KEY_SUBAGENT_ENABLED,
    KEY_SUBAGENT_MAX_CONCURRENT, KEY_SUBAGENT_MAX_DEPTH, KEY_SUBAGENT_MAX_MODEL_CALLS,
    KEY_SUBAGENT_MAX_WAIT_MS, KEY_TOOLS_ALWAYS_LOAD_TOOLS, KEY_TOOLS_BACKGROUND_AUTO_DELIVER,
    KEY_TOOLS_BACKGROUND_MAX_CONCURRENT, KEY_TOOLS_BACKGROUND_MAX_OUTPUT_BYTES,
    KEY_TOOLS_BACKGROUND_MAX_WAIT_MS, KEY_TOOLS_COMMAND_PTY_COLS,
    KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES, KEY_TOOLS_COMMAND_PTY_ROWS, KEY_TOOLS_COMMAND_SHELL,
    KEY_TOOLS_COMMAND_SHELL_PATH, KEY_TOOLS_COMMAND_TIMEOUT_MS, KEY_TOOLS_DEFERRED_TOOLS,
    KEY_TOOLS_TOOL_SEARCH_DEFAULT_LIMIT, KEY_TOOLS_TOOL_SEARCH_ENABLED,
};
use crate::harness::background::BackgroundSettings;
use crate::harness::skills::SkillSettings;
use crate::harness::subagent::SubagentSettings;
use crate::harness::terminal::TerminalShell;
use crate::harness::tools::ToolSearchSettings;
use crate::runtime_config::readers::{
    bool_value, invalid_value, optional_string, string_list_value, string_value, u16_value,
    u64_value, usize_value,
};
use crate::runtime_config::types::RuntimeConfigError;

pub(super) struct CommandSettings {
    pub(super) shell: TerminalShell,
    pub(super) timeout_ms: u64,
    pub(super) cols: u16,
    pub(super) rows: u16,
    pub(super) max_capture_bytes: usize,
    pub(super) shell_path: Option<String>,
}

pub(super) async fn resolve_command_settings(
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

pub(super) async fn resolve_background_settings(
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

pub(super) async fn resolve_subagent_settings(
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

pub(super) async fn resolve_skills_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SkillSettings, RuntimeConfigError> {
    Ok(SkillSettings {
        enabled: bool_value(resolver, KEY_SKILLS_ENABLED, scope).await?,
        max_tokens: u64_value(resolver, KEY_SKILLS_MAX_TOKENS, scope).await?,
        search_enabled: bool_value(resolver, KEY_SKILLS_SEARCH_ENABLED, scope).await?,
        search_default_limit: usize_value(resolver, KEY_SKILLS_SEARCH_DEFAULT_LIMIT, scope).await?,
    })
}

pub(super) async fn resolve_tool_search_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<ToolSearchSettings, RuntimeConfigError> {
    Ok(ToolSearchSettings {
        enabled: bool_value(resolver, KEY_TOOLS_TOOL_SEARCH_ENABLED, scope).await?,
        deferred_tools: string_list_value(resolver, KEY_TOOLS_DEFERRED_TOOLS, scope).await?,
        always_load_tools: string_list_value(resolver, KEY_TOOLS_ALWAYS_LOAD_TOOLS, scope).await?,
        default_limit: usize_value(resolver, KEY_TOOLS_TOOL_SEARCH_DEFAULT_LIMIT, scope).await?,
    })
}
