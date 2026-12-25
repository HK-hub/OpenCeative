//! 统一执行句柄：屏蔽 pipe 与 PTY 差异，提供输入、缩放、等待与终止。

use std::fmt;

use super::pipe::PipeHandle;
use super::pty::PtyHandle;
use super::types::{CancelToken, ExecutionEnvironmentError, ExecutionOutput, TerminalSize};

/// 已启动命令的执行句柄。
pub struct ExecutionHandle {
    inner: HandleInner,
}

enum HandleInner {
    Pipe(PipeHandle),
    Pty(PtyHandle),
}

impl ExecutionHandle {
    pub(super) fn pipe(handle: PipeHandle) -> Self {
        Self {
            inner: HandleInner::Pipe(handle),
        }
    }

    pub(super) fn pty(handle: PtyHandle) -> Self {
        Self {
            inner: HandleInner::Pty(handle),
        }
    }

    /// 是否运行在 PTY 模式。
    pub fn is_pty(&self) -> bool {
        matches!(self.inner, HandleInner::Pty(_))
    }

    /// 向子进程标准输入写入数据（PTY 写入终端输入队列）。
    pub async fn write_stdin(&mut self, data: &[u8]) -> Result<(), ExecutionEnvironmentError> {
        match &mut self.inner {
            HandleInner::Pipe(handle) => handle.write_stdin(data).await,
            HandleInner::Pty(handle) => handle.write_stdin(data).await,
        }
    }

    /// 调整 PTY 终端尺寸；pipe 模式返回不支持错误。
    pub fn resize(&self, size: TerminalSize) -> Result<(), ExecutionEnvironmentError> {
        match &self.inner {
            HandleInner::Pipe(_) => Err(ExecutionEnvironmentError::UnsupportedOperation(
                "pipe 模式不支持 resize",
            )),
            HandleInner::Pty(handle) => handle.resize(size),
        }
    }

    /// 等待命令结束；支持超时与取消，取消/超时会终止进程。
    pub async fn wait(
        self,
        cancel: CancelToken,
    ) -> Result<ExecutionOutput, ExecutionEnvironmentError> {
        match self.inner {
            HandleInner::Pipe(handle) => handle.wait(cancel).await,
            HandleInner::Pty(handle) => handle.wait(cancel).await,
        }
    }

    /// 主动终止已启动的进程（PTY 在 Unix 上终止整个进程组）。
    pub fn terminate(&mut self) -> Result<(), ExecutionEnvironmentError> {
        match &mut self.inner {
            HandleInner::Pipe(handle) => handle.terminate(),
            HandleInner::Pty(handle) => handle.terminate(),
        }
    }
}

impl fmt::Debug for ExecutionHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExecutionHandle")
            .field("mode", &if self.is_pty() { "pty" } else { "pipe" })
            .finish()
    }
}
