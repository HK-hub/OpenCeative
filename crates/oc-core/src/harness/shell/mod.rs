//! 用户显式 Shell 执行端口：统一复用工具执行管线的策略、审批、执行环境与审计。
//!
//! Shell 模式不是模型发起的工具调用，但不得绕过安全边界；默认实现通过
//! [`crate::harness::tool_executor::ToolExecutor`] 执行 `run_command`，
//! 仅把事件写入策略切换为由本适配器记录最终结果。

mod ports;
mod service;
mod settings;
mod types;

pub use ports::{ShellError, ShellFuture, UserShell};
pub use service::{DefaultUserShell, UserShellDeps};
pub use settings::{
    DEFAULT_SHELL_MAX_COMMAND_CHARS, DEFAULT_SHELL_MAX_CONCURRENT_PER_SESSION,
    MAX_SHELL_MAX_COMMAND_CHARS, MAX_SHELL_MAX_CONCURRENT_PER_SESSION, ShellSettings,
    ShellSettingsError,
};
pub use types::{UserShellRequest, UserShellResult, UserShellStatus};
