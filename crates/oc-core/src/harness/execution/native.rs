//! 真实本机执行环境（默认）：不做 OS 级隔离。

use std::process::Stdio;

use tokio::process::Command;

use super::environment::ExecutionEnvironment;
use super::types::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironmentError, ExecutionEnvironmentKind,
    ExecutionFuture, ExecutionHandle, ExecutionRequest, PreparedExecution,
};

/// 真实本机执行环境（默认）：不做 OS 级隔离。
#[derive(Debug, Default)]
pub struct NativeExecutionEnvironment;

impl NativeExecutionEnvironment {
    fn validate_request(
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        if request.program.trim().is_empty() {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "program 不能为空".to_owned(),
            ));
        }
        if request.timeout_ms == 0 {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "timeout_ms 必须大于 0".to_owned(),
            ));
        }
        if !request.cwd.is_dir() {
            return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                "工作目录不存在或不是目录：{}",
                request.cwd.display()
            )));
        }
        Ok(PreparedExecution { request })
    }
}

impl ExecutionEnvironment for NativeExecutionEnvironment {
    fn kind(&self) -> ExecutionEnvironmentKind {
        ExecutionEnvironmentKind::Native
    }

    fn capabilities(&self) -> ExecutionCapabilities {
        ExecutionCapabilities {
            kind: ExecutionEnvironmentKind::Native,
            available: true,
            process_isolation: false,
            filesystem_isolation: false,
            network_isolation: false,
            pty_supported: false,
        }
    }

    fn check_available(&self) -> Result<(), ExecutionEnvironmentError> {
        Ok(())
    }

    fn prepare(
        &self,
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        Self::validate_request(request)
    }

    fn spawn(
        &self,
        prepared: PreparedExecution,
        cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ExecutionEnvironmentError::Cancelled);
            }
            let request = prepared.request;
            let child = Command::new(&request.program)
                .args(&request.args)
                .current_dir(&request.cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))?;
            Ok(ExecutionHandle::new(child, request.timeout_ms))
        })
    }
}
