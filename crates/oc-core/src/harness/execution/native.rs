//! 真实本机执行环境（默认）：不做 OS 级隔离。

use std::process::Stdio;

use tokio::process::Command;

use super::environment::ExecutionEnvironment;
use super::handle::ExecutionHandle;
use super::pipe::PipeHandle;
use super::pty;
use super::streaming::StreamingProcess;
use super::types::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironmentError, ExecutionEnvironmentKind,
    ExecutionFuture, ExecutionMode, ExecutionRequest, MAX_PTY_CAPTURE_BYTES, MIN_PTY_CAPTURE_BYTES,
    PreparedExecution,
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
        if matches!(request.timeout_ms, Some(0)) {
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
        if let ExecutionMode::Pty(size) = request.mode {
            if !pty::is_supported() {
                return Err(ExecutionEnvironmentError::Unavailable(
                    "当前平台不支持 PTY".to_owned(),
                ));
            }
            size.validate()?;
            if request.max_output_bytes < MIN_PTY_CAPTURE_BYTES
                || request.max_output_bytes > MAX_PTY_CAPTURE_BYTES
            {
                return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                    "PTY 输出捕获上限必须在 {MIN_PTY_CAPTURE_BYTES}..={MAX_PTY_CAPTURE_BYTES} 字节范围内"
                )));
            }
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
            pty_supported: pty::is_supported(),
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
            match request.mode {
                ExecutionMode::Pipe => spawn_pipe(request).map(ExecutionHandle::pipe),
                ExecutionMode::Pty(_) => {
                    let handle = tokio::task::spawn_blocking(move || pty::spawn(request))
                        .await
                        .map_err(|error| {
                            ExecutionEnvironmentError::Io(format!("PTY 启动任务失败：{error}"))
                        })?
                        .map(ExecutionHandle::pty)?;
                    Ok(handle)
                }
            }
        })
    }

    fn spawn_streaming(
        &self,
        prepared: PreparedExecution,
    ) -> ExecutionFuture<'_, Result<StreamingProcess, ExecutionEnvironmentError>> {
        Box::pin(async move {
            let request = prepared.request;
            if matches!(request.mode, ExecutionMode::Pty(_)) {
                return Err(ExecutionEnvironmentError::UnsupportedOperation(
                    "流式进程仅支持 pipe 模式",
                ));
            }
            let mut command = Command::new(&request.program);
            command
                .args(&request.args)
                .current_dir(&request.cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            // 独立进程组便于终止整棵进程树（Unix）；Windows 由 StreamingProcess 用 taskkill /T 处理。
            #[cfg(unix)]
            command.process_group(0);
            let child = command
                .spawn()
                .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))?;
            Ok(StreamingProcess::new(child))
        })
    }
}

fn spawn_pipe(request: ExecutionRequest) -> Result<PipeHandle, ExecutionEnvironmentError> {
    let child = Command::new(&request.program)
        .args(&request.args)
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))?;
    Ok(PipeHandle::new(child, request.timeout_ms))
}
