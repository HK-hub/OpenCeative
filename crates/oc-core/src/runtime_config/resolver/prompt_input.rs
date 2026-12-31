//! 提示词输入解析配置（`prompt_input.*`）读取与校验。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_PROMPT_INPUT_COMMANDS_ENABLED, KEY_PROMPT_INPUT_ENABLED,
    KEY_PROMPT_INPUT_MAX_ATTACHMENT_BYTES, KEY_PROMPT_INPUT_MAX_ATTACHMENTS,
    KEY_PROMPT_INPUT_MAX_COMMAND_ARGS_CHARS, KEY_PROMPT_INPUT_MAX_FILE_BYTES,
    KEY_PROMPT_INPUT_MAX_FILE_MENTIONS, KEY_PROMPT_INPUT_MAX_LIST_ENTRIES,
    KEY_PROMPT_INPUT_MAX_SKILL_CHARS, KEY_PROMPT_INPUT_MAX_SKILL_MENTIONS,
    KEY_PROMPT_INPUT_MAX_TOTAL_BYTES,
};
use crate::harness::prompt_input::PromptInputSettings;
use crate::runtime_config::readers::{bool_value, invalid_value, usize_value};
use crate::runtime_config::types::RuntimeConfigError;

pub(super) async fn resolve_prompt_input_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<PromptInputSettings, RuntimeConfigError> {
    let settings = PromptInputSettings {
        enabled: bool_value(resolver, KEY_PROMPT_INPUT_ENABLED, scope).await?,
        commands_enabled: bool_value(resolver, KEY_PROMPT_INPUT_COMMANDS_ENABLED, scope).await?,
        max_file_mentions: usize_value(resolver, KEY_PROMPT_INPUT_MAX_FILE_MENTIONS, scope).await?,
        max_file_bytes: usize_value(resolver, KEY_PROMPT_INPUT_MAX_FILE_BYTES, scope).await?,
        max_total_bytes: usize_value(resolver, KEY_PROMPT_INPUT_MAX_TOTAL_BYTES, scope).await?,
        max_attachment_bytes: usize_value(resolver, KEY_PROMPT_INPUT_MAX_ATTACHMENT_BYTES, scope)
            .await?,
        max_attachments: usize_value(resolver, KEY_PROMPT_INPUT_MAX_ATTACHMENTS, scope).await?,
        max_skill_mentions: usize_value(resolver, KEY_PROMPT_INPUT_MAX_SKILL_MENTIONS, scope)
            .await?,
        max_skill_chars: usize_value(resolver, KEY_PROMPT_INPUT_MAX_SKILL_CHARS, scope).await?,
        max_command_args_chars: usize_value(
            resolver,
            KEY_PROMPT_INPUT_MAX_COMMAND_ARGS_CHARS,
            scope,
        )
        .await?,
        max_list_entries: usize_value(resolver, KEY_PROMPT_INPUT_MAX_LIST_ENTRIES, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_PROMPT_INPUT_ENABLED, error))?;
    Ok(settings)
}
