//! 命令/进程执行环境：真实环境（默认）与沙箱环境两种实现。
//!
//! 执行环境与策略/工具解耦：`run_command` 类工具只依赖
//! [`ExecutionEnvironment`]，由 [`ExecutionEnvironmentResolver`] 根据数据库配置
//! `execution.environment` 选择实现；沙箱不可用时 fail closed，不回退真实环境。

mod environment;
mod handle;
mod native;
mod pipe;
mod pty;
mod resolver;
pub mod sandbox;
mod sandboxed;
mod streaming;
mod types;

pub use environment::ExecutionEnvironment;
pub use handle::ExecutionHandle;
pub use native::NativeExecutionEnvironment;
pub(crate) use pty::TerminalQueryModel;
pub(crate) use pty::terminal_command;
pub use resolver::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
pub use sandboxed::SandboxedExecutionEnvironment;
pub use streaming::StreamingProcess;
pub use types::{
    CancelToken, DEFAULT_PTY_CAPTURE_BYTES, DEFAULT_TERMINAL_COLS, DEFAULT_TERMINAL_ROWS,
    ExecutionCapabilities, ExecutionEnvironmentError, ExecutionEnvironmentKind, ExecutionFuture,
    ExecutionMode, ExecutionOutput, ExecutionRequest, MAX_PTY_CAPTURE_BYTES,
    MAX_TERMINAL_DIMENSION, MIN_PTY_CAPTURE_BYTES, PreparedExecution, TerminalSize,
};
