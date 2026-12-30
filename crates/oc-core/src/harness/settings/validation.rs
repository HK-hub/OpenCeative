//! `HarnessSettings` 命令、输出上限与网页抓取配置校验。

use crate::harness::execution::{
    MAX_PTY_CAPTURE_BYTES, MAX_TERMINAL_DIMENSION, MIN_PTY_CAPTURE_BYTES,
};
use crate::harness::terminal::MAX_TERMINAL_SHELL_PATH_CHARS;

use super::constants::{
    MAX_COMPACTION_MODEL_CHARS, MAX_TOOL_RESULT_KEEP_RECENT, MAX_TOOL_RESULT_PRUNE_CHARS,
    MAX_WEB_FETCH_REDIRECTS, MAX_WEB_FETCH_USER_AGENT_LENGTH,
};
use super::error::HarnessSettingsError;
use super::model::HarnessSettings;

impl HarnessSettings {
    pub(super) fn validate_command_settings(&self) -> Result<(), HarnessSettingsError> {
        if self.command_timeout_ms == 0 {
            return Err(HarnessSettingsError::ZeroCommandTimeout);
        }
        if self.command_pty_cols == 0 || self.command_pty_cols > MAX_TERMINAL_DIMENSION {
            return Err(HarnessSettingsError::InvalidCommandPtyDimension("cols"));
        }
        if self.command_pty_rows == 0 || self.command_pty_rows > MAX_TERMINAL_DIMENSION {
            return Err(HarnessSettingsError::InvalidCommandPtyDimension("rows"));
        }
        if self.command_pty_max_capture_bytes < MIN_PTY_CAPTURE_BYTES
            || self.command_pty_max_capture_bytes > MAX_PTY_CAPTURE_BYTES
        {
            return Err(HarnessSettingsError::InvalidCommandPtyCaptureLimit);
        }
        if let Some(path) = &self.command_shell_path {
            validate_command_shell_path(path)?;
        }
        Ok(())
    }

    pub(super) fn validate_output_limits(&self) -> Result<(), HarnessSettingsError> {
        if self.max_file_read_bytes == 0 {
            return Err(HarnessSettingsError::ZeroFileReadLimit);
        }
        if self.max_tool_output_chars == 0 {
            return Err(HarnessSettingsError::ZeroToolOutputLimit);
        }
        if self.max_list_entries == 0 {
            return Err(HarnessSettingsError::ZeroListEntryLimit);
        }
        let effective_limit = self.effective_context_limit();
        if effective_limit == 0 {
            return Err(HarnessSettingsError::InvalidContextWindow);
        }
        if self.keep_recent_tokens == 0 || self.keep_recent_tokens >= effective_limit {
            return Err(HarnessSettingsError::InvalidKeepRecentTokens);
        }
        if self.max_compaction_input_chars == 0 {
            return Err(HarnessSettingsError::ZeroCompactionInputLimit);
        }
        if let Some(model) = &self.compaction_model
            && (model.trim().is_empty()
                || model.trim() != model
                || model.chars().count() > MAX_COMPACTION_MODEL_CHARS
                || model.chars().any(char::is_control))
        {
            return Err(HarnessSettingsError::InvalidCompactionModel);
        }
        if self.tool_result_keep_recent == 0
            || self.tool_result_keep_recent > MAX_TOOL_RESULT_KEEP_RECENT
        {
            return Err(HarnessSettingsError::InvalidToolResultKeepRecent);
        }
        if self.tool_result_prune_chars > MAX_TOOL_RESULT_PRUNE_CHARS {
            return Err(HarnessSettingsError::InvalidToolResultPruneChars);
        }
        Ok(())
    }

    pub(super) fn validate_web_settings(&self) -> Result<(), HarnessSettingsError> {
        if self.web_fetch_timeout_ms == 0 {
            return Err(HarnessSettingsError::InvalidWebFetch("timeout_ms"));
        }
        if self.web_fetch_max_bytes == 0 {
            return Err(HarnessSettingsError::InvalidWebFetch("max_bytes"));
        }
        if self.web_fetch_max_chars == 0 {
            return Err(HarnessSettingsError::InvalidWebFetch("max_chars"));
        }
        if self.web_fetch_max_redirects > MAX_WEB_FETCH_REDIRECTS {
            return Err(HarnessSettingsError::InvalidWebFetch("max_redirects"));
        }
        if self.web_fetch_user_agent.trim().is_empty()
            || self.web_fetch_user_agent.len() > MAX_WEB_FETCH_USER_AGENT_LENGTH
            || self.web_fetch_user_agent.contains(['\r', '\n'])
        {
            return Err(HarnessSettingsError::InvalidWebFetch("user_agent"));
        }
        self.web_search.validate()?;
        Ok(())
    }
}

fn validate_command_shell_path(path: &str) -> Result<(), HarnessSettingsError> {
    let trimmed = path.trim();
    let invalid = trimmed.is_empty()
        || trimmed.chars().count() > MAX_TERMINAL_SHELL_PATH_CHARS
        || trimmed.chars().any(char::is_control)
        || ((trimmed.contains('/') || trimmed.contains('\\'))
            && !std::path::Path::new(trimmed).is_absolute());
    if invalid {
        return Err(HarnessSettingsError::InvalidCommandShellPath);
    }
    Ok(())
}
