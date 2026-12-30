//! 会话检查点与 Inbox 运行时配置解析。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_CHECKPOINT_CAPTURE_ON_TURN_START, KEY_CHECKPOINT_ENABLED,
    KEY_CHECKPOINT_EXCLUDE_GLOBS, KEY_CHECKPOINT_INCLUDE_IGNORED_FILES,
    KEY_CHECKPOINT_MAX_FILE_BYTES, KEY_CHECKPOINT_MAX_FILES, KEY_CHECKPOINT_MAX_TOTAL_BYTES,
    KEY_CHECKPOINT_OPERATION_TIMEOUT_MS, KEY_CHECKPOINT_RETENTION_COUNT,
    KEY_INBOX_AUTO_START_ON_CONTROLLER_CLAIM, KEY_INBOX_MAX_ATTACHMENTS,
    KEY_INBOX_MAX_CONTENT_CHARS, KEY_INBOX_MAX_PENDING_ITEMS, KEY_INBOX_MAX_TERMINAL_ITEMS,
    KEY_INBOX_REQUIRE_CONTROLLER,
};
use crate::harness::checkpoint::CheckpointSettings;
use crate::harness::inbox::InboxSettings;
use crate::runtime_config::readers::{
    bool_value, invalid_value, string_list_value, u64_value, usize_value,
};
use crate::runtime_config::types::RuntimeConfigError;

pub(super) async fn resolve_checkpoint_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<CheckpointSettings, RuntimeConfigError> {
    let settings = CheckpointSettings {
        enabled: bool_value(resolver, KEY_CHECKPOINT_ENABLED, scope).await?,
        capture_on_turn_start: bool_value(resolver, KEY_CHECKPOINT_CAPTURE_ON_TURN_START, scope)
            .await?,
        include_ignored_files: bool_value(resolver, KEY_CHECKPOINT_INCLUDE_IGNORED_FILES, scope)
            .await?,
        exclude_globs: string_list_value(resolver, KEY_CHECKPOINT_EXCLUDE_GLOBS, scope).await?,
        max_files: usize_value(resolver, KEY_CHECKPOINT_MAX_FILES, scope).await?,
        max_file_bytes: u64_value(resolver, KEY_CHECKPOINT_MAX_FILE_BYTES, scope).await?,
        max_total_bytes: u64_value(resolver, KEY_CHECKPOINT_MAX_TOTAL_BYTES, scope).await?,
        retention_count: usize_value(resolver, KEY_CHECKPOINT_RETENTION_COUNT, scope).await?,
        operation_timeout_ms: u64_value(resolver, KEY_CHECKPOINT_OPERATION_TIMEOUT_MS, scope)
            .await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_CHECKPOINT_ENABLED, error.to_string()))?;
    Ok(settings)
}

pub(super) async fn resolve_inbox_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<InboxSettings, RuntimeConfigError> {
    let settings = InboxSettings {
        max_pending_items: usize_value(resolver, KEY_INBOX_MAX_PENDING_ITEMS, scope).await?,
        max_content_chars: usize_value(resolver, KEY_INBOX_MAX_CONTENT_CHARS, scope).await?,
        max_attachments: usize_value(resolver, KEY_INBOX_MAX_ATTACHMENTS, scope).await?,
        require_controller: bool_value(resolver, KEY_INBOX_REQUIRE_CONTROLLER, scope).await?,
        auto_start_on_controller_claim: bool_value(
            resolver,
            KEY_INBOX_AUTO_START_ON_CONTROLLER_CLAIM,
            scope,
        )
        .await?,
        max_terminal_items: usize_value(resolver, KEY_INBOX_MAX_TERMINAL_ITEMS, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_INBOX_MAX_PENDING_ITEMS, error.to_string()))?;
    Ok(settings)
}
