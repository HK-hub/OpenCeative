//! PTY 句柄：输入、缩放、等待、取消/超时与跨平台终止。

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use portable_pty::{Child, ChildKiller, MasterPty};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::io::{self, CapturedOutput};
use crate::harness::execution::types::{
    CancelToken, ExecutionEnvironmentError, ExecutionOutput, TerminalSize,
};

const READER_DRAIN_GRACE_MS: u64 = 500;
const REAP_GRACE_MS: u64 = 500;

/// 构造 [`PtyHandle`] 所需的启动期部件。
pub(super) struct PtyParts {
    pub(super) child: Box<dyn Child + Send + Sync>,
    pub(super) master: Box<dyn MasterPty + Send>,
    pub(super) killer: Box<dyn ChildKiller + Send + Sync>,
    pub(super) writer_tx: mpsc::Sender<Vec<u8>>,
    pub(super) reader: JoinHandle<()>,
    pub(super) output: Arc<Mutex<CapturedOutput>>,
    pub(super) timeout_ms: u64,
    #[cfg(unix)]
    pub(super) pgid: Option<i32>,
    #[cfg(windows)]
    pub(super) slave: Option<Box<dyn portable_pty::SlavePty + Send>>,
}

/// PTY 模式下的子进程句柄。
pub(in crate::harness::execution) struct PtyHandle {
    child: Option<Box<dyn Child + Send + Sync>>,
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    killer: Arc<Mutex<Option<Box<dyn ChildKiller + Send + Sync>>>>,
    writer_tx: Option<mpsc::Sender<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
    output: Arc<Mutex<CapturedOutput>>,
    timeout_ms: u64,
    #[cfg(unix)]
    pgid: Option<i32>,
    #[cfg(windows)]
    slave: Option<Box<dyn portable_pty::SlavePty + Send>>,
}

impl PtyHandle {
    pub(super) fn new(parts: PtyParts) -> Self {
        Self {
            child: Some(parts.child),
            master: Arc::new(Mutex::new(Some(parts.master))),
            killer: Arc::new(Mutex::new(Some(parts.killer))),
            writer_tx: Some(parts.writer_tx),
            reader: Some(parts.reader),
            output: parts.output,
            timeout_ms: parts.timeout_ms,
            #[cfg(unix)]
            pgid: parts.pgid,
            #[cfg(windows)]
            slave: parts.slave,
        }
    }

    /// 写入终端输入队列。
    pub(in crate::harness::execution) async fn write_stdin(
        &mut self,
        data: &[u8],
    ) -> Result<(), ExecutionEnvironmentError> {
        let sender = self
            .writer_tx
            .as_ref()
            .ok_or_else(|| ExecutionEnvironmentError::Io("PTY 输入通道已关闭".to_owned()))?;
        sender
            .send(data.to_vec())
            .await
            .map_err(|_| ExecutionEnvironmentError::Io("PTY 进程已结束".to_owned()))
    }

    /// 调整终端尺寸。
    pub(in crate::harness::execution) fn resize(
        &self,
        size: TerminalSize,
    ) -> Result<(), ExecutionEnvironmentError> {
        size.validate()?;
        let guard = self.master.lock().unwrap_or_else(PoisonError::into_inner);
        let master = guard
            .as_ref()
            .ok_or_else(|| ExecutionEnvironmentError::Io("PTY 已关闭".to_owned()))?;
        master
            .resize(super::to_pty_size(size))
            .map_err(super::map_pty_error)
    }

    /// 主动终止子进程；对已结束进程保持幂等。
    pub(in crate::harness::execution) fn terminate(
        &mut self,
    ) -> Result<(), ExecutionEnvironmentError> {
        self.terminate_inner()
    }

    /// 等待子进程结束，处理取消、超时、输出排空与资源回收。
    pub(in crate::harness::execution) async fn wait(
        mut self,
        mut cancel: CancelToken,
    ) -> Result<ExecutionOutput, ExecutionEnvironmentError> {
        if *cancel.borrow() {
            let _ = self.terminate_inner();
            return Err(ExecutionEnvironmentError::Cancelled);
        }
        let Some(mut child) = self.child.take() else {
            return Err(ExecutionEnvironmentError::Io(
                "PTY 子进程句柄不可用".to_owned(),
            ));
        };
        let mut wait_task = tokio::task::spawn_blocking(move || child.wait());
        let outcome = await_child(&mut wait_task, &mut cancel, self.timeout_ms).await;
        let status = match outcome {
            WaitOutcome::Exited(Ok(status)) => status,
            WaitOutcome::Exited(Err(error)) => {
                self.shutdown_transport();
                self.disarm();
                return Err(ExecutionEnvironmentError::Io(error.to_string()));
            }
            WaitOutcome::JoinError(message) => {
                let _ = self.terminate_inner();
                self.shutdown_transport();
                return Err(ExecutionEnvironmentError::Io(message));
            }
            WaitOutcome::Cancelled => {
                self.terminate_and_reap(&mut wait_task).await;
                return Err(ExecutionEnvironmentError::Cancelled);
            }
            WaitOutcome::TimedOut => {
                self.terminate_and_reap(&mut wait_task).await;
                return Err(ExecutionEnvironmentError::Timeout(self.timeout_ms));
            }
        };
        self.shutdown_transport();
        let stdout = self.drain_output().await;
        self.disarm();
        Ok(ExecutionOutput {
            success: status.success(),
            exit_code: io::exit_code_from_status(&status),
            stdout,
            stderr: String::new(),
        })
    }

    async fn terminate_and_reap(
        &mut self,
        wait_task: &mut JoinHandle<std::io::Result<portable_pty::ExitStatus>>,
    ) {
        let _ = self.terminate_inner();
        let _ = tokio::time::timeout(Duration::from_millis(REAP_GRACE_MS), wait_task).await;
        self.shutdown_transport();
    }

    fn terminate_inner(&mut self) -> Result<(), ExecutionEnvironmentError> {
        #[cfg(unix)]
        if let Some(pgid) = self.pgid {
            let killed_group = kill_unix_group(pgid)?;
            self.pgid = None;
            if !killed_group {
                // 子进程可能尚未完成 setsid，进程组还不存在；直接向子进程发 SIGKILL 兜底。
                kill_unix_process(pgid)?;
            }
            self.take_killer();
            return Ok(());
        }
        let Some(mut killer) = self.take_killer() else {
            return Ok(());
        };
        #[cfg(windows)]
        {
            // portable-pty 0.9.0 的 WinChildKiller::kill 返回值不可靠：TerminateProcess
            // 成功时可能返回缓存的 OS 错误，失败时反而返回 Ok。这里按上游语义取反处理，
            // 失败时保留 killer 供 wait/Drop 重试；最终以 child.wait 的退出状态为准。
            if killer.kill().is_ok() {
                self.store_killer(killer);
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            killer
                .kill()
                .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
        }
    }

    fn take_killer(&self) -> Option<Box<dyn ChildKiller + Send + Sync>> {
        self.killer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    #[cfg(windows)]
    fn store_killer(&self, killer: Box<dyn ChildKiller + Send + Sync>) {
        *self.killer.lock().unwrap_or_else(PoisonError::into_inner) = Some(killer);
    }

    fn close_stdin(&mut self) {
        self.writer_tx.take();
    }

    fn shutdown_transport(&mut self) {
        self.close_stdin();
        // Windows ConPTY 的输出管道必须等伪控制台关闭才会 EOF/刷新尾部输出；
        // Unix 侧读者会随子进程退出自然 EOF，无需提前关闭 master。
        #[cfg(windows)]
        {
            self.slave.take();
            self.master
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
        }
    }

    fn disarm(&mut self) {
        self.close_stdin();
        self.take_killer();
        #[cfg(unix)]
        {
            self.pgid = None;
        }
    }

    async fn drain_output(&mut self) -> String {
        let mut timed_out = false;
        if let Some(reader) = self.reader.take()
            && tokio::time::timeout(Duration::from_millis(READER_DRAIN_GRACE_MS), reader)
                .await
                .is_err()
        {
            timed_out = true;
        }
        #[cfg(unix)]
        if timed_out && let Some(pgid) = self.pgid.take() {
            // 子进程已退出但后代仍持有 slave 时，清理进程组以释放阻塞读者线程。
            let _ = kill_unix_group(pgid);
        }
        let _ = timed_out;
        let guard = self.output.lock().unwrap_or_else(PoisonError::into_inner);
        io::render_captured(&guard)
    }
}

impl Drop for PtyHandle {
    fn drop(&mut self) {
        let _ = self.terminate_inner();
        self.shutdown_transport();
    }
}

enum WaitOutcome {
    Exited(std::io::Result<portable_pty::ExitStatus>),
    Cancelled,
    TimedOut,
    JoinError(String),
}

async fn await_child(
    wait_task: &mut JoinHandle<std::io::Result<portable_pty::ExitStatus>>,
    cancel: &mut CancelToken,
    timeout_ms: u64,
) -> WaitOutcome {
    tokio::select! {
        _ = cancel.changed() => WaitOutcome::Cancelled,
        result = tokio::time::timeout(
            Duration::from_millis(timeout_ms.max(1)),
            wait_task,
        ) => match result {
            Err(_) => WaitOutcome::TimedOut,
            Ok(Ok(Ok(status))) => WaitOutcome::Exited(Ok(status)),
            Ok(Ok(Err(error))) => WaitOutcome::Exited(Err(error)),
            Ok(Err(join_error)) => WaitOutcome::JoinError(join_error.to_string()),
        }
    }
}

#[cfg(unix)]
fn kill_unix_group(pgid: i32) -> Result<bool, ExecutionEnvironmentError> {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    match killpg(Pid::from_raw(pgid), Signal::SIGKILL) {
        Ok(()) => Ok(true),
        Err(nix::errno::Errno::ESRCH) => Ok(false),
        Err(error) => Err(ExecutionEnvironmentError::Io(error.to_string())),
    }
}

#[cfg(unix)]
fn kill_unix_process(pid: i32) -> Result<(), ExecutionEnvironmentError> {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    match kill(Pid::from_raw(pid), Signal::SIGKILL) {
        Ok(()) | Err(nix::errno::Errno::ESRCH) => Ok(()),
        Err(error) => Err(ExecutionEnvironmentError::Io(error.to_string())),
    }
}
