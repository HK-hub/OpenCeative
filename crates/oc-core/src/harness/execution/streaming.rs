//! 流式进程句柄：后台任务等非阻塞场景下增量读取输出并管理生命周期。

use tokio::process::{Child, ChildStderr, ChildStdout};

use super::types::ExecutionEnvironmentError;

/// 流式进程句柄。
///
/// 与 [`super::ExecutionHandle`] 的区别：不捕获全量输出、不施加执行超时，
/// 输出由调用方通过 [`take_stdout`](Self::take_stdout) /
/// [`take_stderr`](Self::take_stderr) 接管增量读取，生命周期由调用方通过
/// [`wait`](Self::wait) / [`terminate`](Self::terminate) 管理。
///
/// 失败语义：进程销毁时若仍未退出，`kill_on_drop` 会终止子进程，避免遗留孤儿进程。
pub struct StreamingProcess {
    child: Child,
    #[cfg(unix)]
    pgid: Option<i32>,
    #[cfg(windows)]
    pid: Option<u32>,
}

impl StreamingProcess {
    /// 由已启动且带管道输出的子进程构造。
    pub(super) fn new(child: Child) -> Self {
        let raw_id = child.id();
        Self {
            child,
            #[cfg(unix)]
            pgid: raw_id.map(|id| id as i32),
            #[cfg(windows)]
            pid: raw_id,
        }
    }

    /// 进程标识；进程已退出或无标识时返回 `None`。
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }

    /// 接管标准输出读取端；仅首次调用返回 `Some`。
    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    /// 接管标准错误读取端；仅首次调用返回 `Some`。
    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    /// 非阻塞查询退出码；`Ok(None)` 表示仍在运行。
    pub fn try_wait(&mut self) -> Result<Option<i32>, ExecutionEnvironmentError> {
        self.child
            .try_wait()
            .map(|status| status.and_then(|value| value.code()))
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
    }

    /// 等待进程退出并返回退出码；被信号终止时退出码为 `None`。
    pub async fn wait(&mut self) -> Result<Option<i32>, ExecutionEnvironmentError> {
        self.child
            .wait()
            .await
            .map(|status| status.code())
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
    }

    /// 终止进程树（不阻塞等待退出）。
    ///
    /// Unix 向子进程所在进程组发送 `SIGKILL`（启动时已置于独立进程组）；
    /// Windows 使用系统 `taskkill /T /F` 终止进程树并对直接子进程兜底，
    /// 避免 `cmd /C` 等包装进程退出后后代进程继续占用输出管道。
    pub fn terminate(&mut self) -> Result<(), ExecutionEnvironmentError> {
        #[cfg(unix)]
        if let Some(pgid) = self.pgid.take() {
            use nix::sys::signal::{Signal, killpg};
            use nix::unistd::Pid;
            match killpg(Pid::from_raw(pgid), Signal::SIGKILL) {
                Ok(()) => return Ok(()),
                Err(nix::errno::Errno::ESRCH) => {
                    // 进程组已退出：退回直接终止子进程，保持幂等。
                    let _ = self.child.start_kill();
                    return Ok(());
                }
                Err(error) => {
                    return Err(ExecutionEnvironmentError::Io(error.to_string()));
                }
            }
        }
        #[cfg(windows)]
        if let Some(pid) = self.pid.take() {
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            let _ = self.child.start_kill();
            return Ok(());
        }
        self.child
            .start_kill()
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
    }
}

impl std::fmt::Debug for StreamingProcess {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StreamingProcess")
            .field("id", &self.id())
            .finish()
    }
}
