//! 沙箱执行环境占位：后端未实现时明确不可用（fail closed）。

use super::environment::ExecutionEnvironment;
use super::handle::ExecutionHandle;
use super::types::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironmentError, ExecutionEnvironmentKind,
    ExecutionFuture, ExecutionRequest, PreparedExecution,
};

const SANDBOX_UNAVAILABLE_REASON: &str = "沙箱执行后端尚未实现";

/// 沙箱执行环境：当前平台后端未实现时明确不可用（fail closed）。
#[derive(Debug, Default)]
pub struct SandboxedExecutionEnvironment;

impl ExecutionEnvironment for SandboxedExecutionEnvironment {
    fn kind(&self) -> ExecutionEnvironmentKind {
        ExecutionEnvironmentKind::Sandboxed
    }

    fn capabilities(&self) -> ExecutionCapabilities {
        ExecutionCapabilities {
            kind: ExecutionEnvironmentKind::Sandboxed,
            available: false,
            process_isolation: false,
            filesystem_isolation: false,
            network_isolation: false,
            pty_supported: false,
        }
    }

    fn check_available(&self) -> Result<(), ExecutionEnvironmentError> {
        Err(ExecutionEnvironmentError::Unavailable(
            SANDBOX_UNAVAILABLE_REASON.to_owned(),
        ))
    }

    fn prepare(
        &self,
        _request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        self.check_available()?;
        Err(ExecutionEnvironmentError::Unavailable(
            SANDBOX_UNAVAILABLE_REASON.to_owned(),
        ))
    }

    fn spawn(
        &self,
        _prepared: PreparedExecution,
        _cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>> {
        Box::pin(async {
            Err(ExecutionEnvironmentError::Unavailable(
                SANDBOX_UNAVAILABLE_REASON.to_owned(),
            ))
        })
    }
}
