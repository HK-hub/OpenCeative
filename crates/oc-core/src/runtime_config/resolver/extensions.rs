//! Hook、项目指令与待办配置解析（从基础设置解析中拆出以控制文件规模）。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_HOOKS_COMMANDS, KEY_HOOKS_ENABLED,
    KEY_HOOKS_LISTENER_FAILURE_MODE, KEY_HOOKS_LISTENER_TIMEOUT_MS, KEY_HOOKS_MAX_BACKGROUND_TASKS,
    KEY_HOOKS_MAX_CONTEXT_CHARS, KEY_HOOKS_PARALLEL_LISTENERS,
    KEY_HOOKS_REQUEST_FINISH_MAX_RETRIES, KEY_HOOKS_STOP_FEEDBACK_MAX_CHARS,
    KEY_INSTRUCTIONS_MAX_CACHED_WORKSPACES, KEY_INSTRUCTIONS_MAX_DIRS,
    KEY_INSTRUCTIONS_MAX_FILE_BYTES, KEY_INSTRUCTIONS_MAX_TOTAL_BYTES,
    KEY_INSTRUCTIONS_MAX_TRACKED_DIRS, KEY_TODO_MAX_ACTIVE_FORM_CHARS, KEY_TODO_MAX_CONTENT_CHARS,
    KEY_TODO_MAX_ITEMS,
};
use crate::harness::context::InstructionSettings;
use crate::harness::hooks::{HookCommandConfig, HookFailureMode, HooksSettings};
use crate::harness::todo::TodoSettings;
use crate::runtime_config::readers::{
    bool_value, invalid_value, string_value, u16_value, u64_value, usize_value,
};
use crate::runtime_config::types::RuntimeConfigError;

pub(super) async fn resolve_hooks_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<HooksSettings, RuntimeConfigError> {
    let resolved = resolver
        .resolve(KEY_HOOKS_COMMANDS, scope)
        .await
        .map_err(RuntimeConfigError::Config)?;
    let commands: Vec<HookCommandConfig> =
        serde_json::from_value(resolved.value).map_err(|error| {
            invalid_value(
                KEY_HOOKS_COMMANDS,
                format!("解析命令 Hook 数组失败：{error}"),
            )
        })?;
    let failure_mode_raw = string_value(resolver, KEY_HOOKS_LISTENER_FAILURE_MODE, scope).await?;
    let listener_failure_mode = HookFailureMode::parse(&failure_mode_raw).ok_or_else(|| {
        invalid_value(
            KEY_HOOKS_LISTENER_FAILURE_MODE,
            format!("不支持的 Hook 失败策略：{failure_mode_raw}"),
        )
    })?;
    let settings = HooksSettings {
        commands,
        enabled: bool_value(resolver, KEY_HOOKS_ENABLED, scope).await?,
        parallel_listeners: bool_value(resolver, KEY_HOOKS_PARALLEL_LISTENERS, scope).await?,
        max_background_tasks: usize_value(resolver, KEY_HOOKS_MAX_BACKGROUND_TASKS, scope).await?,
        max_context_chars: usize_value(resolver, KEY_HOOKS_MAX_CONTEXT_CHARS, scope).await?,
        listener_timeout_ms: u64_value(resolver, KEY_HOOKS_LISTENER_TIMEOUT_MS, scope).await?,
        listener_failure_mode,
        stop_feedback_max_chars: usize_value(resolver, KEY_HOOKS_STOP_FEEDBACK_MAX_CHARS, scope)
            .await?,
        request_finish_max_retries: u32::from(
            u16_value(resolver, KEY_HOOKS_REQUEST_FINISH_MAX_RETRIES, scope).await?,
        ),
    };
    settings.validate().map_err(|error| {
        invalid_value(KEY_HOOKS_COMMANDS, format!("Hook 配置校验失败：{error}"))
    })?;
    Ok(settings)
}

pub(super) async fn resolve_instructions_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<InstructionSettings, RuntimeConfigError> {
    let settings = InstructionSettings {
        max_dirs: usize_value(resolver, KEY_INSTRUCTIONS_MAX_DIRS, scope).await?,
        max_file_bytes: usize_value(resolver, KEY_INSTRUCTIONS_MAX_FILE_BYTES, scope).await?,
        max_total_bytes: usize_value(resolver, KEY_INSTRUCTIONS_MAX_TOTAL_BYTES, scope).await?,
        max_cached_workspaces: usize_value(resolver, KEY_INSTRUCTIONS_MAX_CACHED_WORKSPACES, scope)
            .await?,
        max_tracked_dirs: usize_value(resolver, KEY_INSTRUCTIONS_MAX_TRACKED_DIRS, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_INSTRUCTIONS_MAX_DIRS, error))?;
    Ok(settings)
}

pub(super) async fn resolve_todo_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<TodoSettings, RuntimeConfigError> {
    let settings = TodoSettings {
        max_items: usize_value(resolver, KEY_TODO_MAX_ITEMS, scope).await?,
        max_content_chars: usize_value(resolver, KEY_TODO_MAX_CONTENT_CHARS, scope).await?,
        max_active_form_chars: usize_value(resolver, KEY_TODO_MAX_ACTIVE_FORM_CHARS, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_TODO_MAX_ITEMS, error))?;
    Ok(settings)
}
