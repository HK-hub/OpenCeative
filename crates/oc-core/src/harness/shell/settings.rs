//! 用户 Shell 模式配置与校验。

use serde::{Deserialize, Serialize};

/// 单条 Shell 命令默认最大字符数。
pub const DEFAULT_SHELL_MAX_COMMAND_CHARS: usize = 16_000;
/// 单条 Shell 命令允许的最小字符数。
pub const MIN_SHELL_MAX_COMMAND_CHARS: usize = 1;
/// 单条 Shell 命令允许的最大字符数。
pub const MAX_SHELL_MAX_COMMAND_CHARS: usize = 64_000;
/// 单会话默认最大并发 Shell 数。
pub const DEFAULT_SHELL_MAX_CONCURRENT_PER_SESSION: u32 = 1;
/// 单会话允许的最大并发 Shell 数。
pub const MAX_SHELL_MAX_CONCURRENT_PER_SESSION: u32 = 4;

/// 用户 Shell 模式配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellSettings {
    /// 是否允许 TUI `!` Shell 模式。
    pub enabled: bool,
    /// 单条命令允许的最大字符数。
    pub max_command_chars: usize,
    /// 单会话允许同时运行的 Shell 数。
    pub max_concurrent_per_session: u32,
}

impl Default for ShellSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_command_chars: DEFAULT_SHELL_MAX_COMMAND_CHARS,
            max_concurrent_per_session: DEFAULT_SHELL_MAX_CONCURRENT_PER_SESSION,
        }
    }
}

impl ShellSettings {
    /// 校验范围约束。
    pub fn validate(&self) -> Result<(), ShellSettingsError> {
        if !(MIN_SHELL_MAX_COMMAND_CHARS..=MAX_SHELL_MAX_COMMAND_CHARS)
            .contains(&self.max_command_chars)
        {
            return Err(ShellSettingsError::InvalidMaxCommandChars);
        }
        if self.max_concurrent_per_session == 0
            || self.max_concurrent_per_session > MAX_SHELL_MAX_CONCURRENT_PER_SESSION
        {
            return Err(ShellSettingsError::InvalidMaxConcurrent);
        }
        Ok(())
    }
}

/// Shell 配置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShellSettingsError {
    /// 命令字符上限无效。
    #[error(
        "shell.max_command_chars 必须在 {MIN_SHELL_MAX_COMMAND_CHARS}..={MAX_SHELL_MAX_COMMAND_CHARS} 范围内"
    )]
    InvalidMaxCommandChars,
    /// 单会话并发上限无效。
    #[error(
        "shell.max_concurrent_per_session 必须在 1..={MAX_SHELL_MAX_CONCURRENT_PER_SESSION} 范围内"
    )]
    InvalidMaxConcurrent,
}
