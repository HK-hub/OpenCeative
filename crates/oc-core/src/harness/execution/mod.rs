//! 命令/进程执行环境：真实环境（默认）与沙箱环境两种实现。
//!
//! 执行环境与策略/工具解耦：`run_command` 类工具只依赖
//! [`ExecutionEnvironment`]，由 [`ExecutionEnvironmentResolver`] 根据数据库配置
//! `execution.environment` 选择实现；沙箱不可用时 fail closed，不回退真实环境。

mod environment;
mod native;
mod resolver;
mod sandboxed;
mod types;

pub use environment::ExecutionEnvironment;
pub use native::NativeExecutionEnvironment;
pub use resolver::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
pub use sandboxed::SandboxedExecutionEnvironment;
pub use types::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironmentError, ExecutionEnvironmentKind,
    ExecutionFuture, ExecutionHandle, ExecutionOutput, ExecutionRequest, PreparedExecution,
};
