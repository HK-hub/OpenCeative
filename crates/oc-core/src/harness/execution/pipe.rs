//! Pipe 模式执行句柄：基于 `tokio::process::Child` 的标准流与 stdin 写入。

use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use super::types::{CancelToken, ExecutionEnvironmentError, ExecutionOutput};

/// Pipe 模式下的子进程句柄。
#[derive(Debug)]
pub(super) struct PipeHandle {
    child: tokio::process::Child,
    timeout_ms: Option<u64>,
}

impl PipeHandle {
    pub(super) fn new(child: tokio::process::Child, timeout_ms: Option<u64>) -> Self {
        Self { child, timeout_ms }
    }

    pub(super) async fn write_stdin(
        &mut self,
        data: &[u8],
    ) -> Result<(), ExecutionEnvironmentError> {
        let stdin =
            self.child.stdin.as_mut().ok_or_else(|| {
                ExecutionEnvironmentError::Io("pipe 子进程 stdin 不可用".to_owned())
            })?;
        stdin
            .write_all(data)
            .await
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))?;
        stdin
            .flush()
            .await
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
    }

    pub(super) async fn wait(
        mut self,
        mut cancel: CancelToken,
    ) -> Result<ExecutionOutput, ExecutionEnvironmentError> {
        drop(self.child.stdin.take());
        if *cancel.borrow() {
            return Err(ExecutionEnvironmentError::Cancelled);
        }
        let timeout_ms = self.timeout_ms;
        let output_future = self.child.wait_with_output();
        tokio::pin!(output_future);
        match timeout_ms {
            Some(limit) => tokio::select! {
                _ = cancel.changed() => Err(ExecutionEnvironmentError::Cancelled),
                result = timeout(Duration::from_millis(limit), output_future) => {
                    match result {
                        Err(_) => Err(ExecutionEnvironmentError::Timeout(limit)),
                        Ok(Err(error)) => Err(ExecutionEnvironmentError::Io(error.to_string())),
                        Ok(Ok(output)) => Ok(into_output(output)),
                    }
                }
            },
            None => tokio::select! {
                _ = cancel.changed() => Err(ExecutionEnvironmentError::Cancelled),
                result = output_future => match result {
                    Err(error) => Err(ExecutionEnvironmentError::Io(error.to_string())),
                    Ok(output) => Ok(into_output(output)),
                },
            },
        }
    }

    pub(super) fn terminate(&mut self) -> Result<(), ExecutionEnvironmentError> {
        self.child
            .start_kill()
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
    }
}

fn into_output(output: std::process::Output) -> ExecutionOutput {
    ExecutionOutput {
        success: output.status.success(),
        exit_code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}
