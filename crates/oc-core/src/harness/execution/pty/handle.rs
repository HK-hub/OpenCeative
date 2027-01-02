//! PTY 句柄：输入、缩放、等待、取消/超时与跨平台终止。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use portable_pty::{Child, ChildKiller, MasterPty};
use tokio::sync::{mpsc, oneshot};

use super::io::{self, CapturedOutput, WaitResult};
use super::query::TerminalQueryModel;
#[cfg(unix)]
use super::terminate::kill_unix_group;
use crate::harness::execution::types::{
    CancelToken, ExecutionEnvironmentError, ExecutionOutput, TerminalSize,
};

const READER_DRAIN_GRACE_MS: u64 = 500;
const REAP_GRACE_MS: u64 = 500;
const INPUT_QUEUE_FULL_MESSAGE: &str = "PTY 输入队列已满，子进程可能未读取输入";
const INPUT_CHANNEL_CLOSED_MESSAGE: &str = "PTY 输入通道已关闭";

/// 构造 [`PtyHandle`] 所需的启动期部件。
pub(super) struct PtyParts {
    pub(super) child: Box<dyn Child + Send + Sync>,
    pub(super) master: Box<dyn MasterPty + Send>,
    pub(super) killer: Box<dyn ChildKiller + Send + Sync>,
    pub(super) writer_tx: mpsc::Sender<Vec<u8>>,
    pub(super) reader_done: oneshot::Receiver<()>,
    pub(super) queries: Arc<Mutex<TerminalQueryModel>>,
    pub(super) output: Arc<Mutex<CapturedOutput>>,
    pub(super) stopped: Arc<AtomicBool>,
    pub(super) timeout_ms: Option<u64>,
    #[cfg(unix)]
    pub(super) pgid: Option<i32>,
    #[cfg(windows)]
    pub(super) slave: Option<Box<dyn portable_pty::SlavePty + Send>>,
}

/// PTY 模式下的子进程句柄。
pub(in crate::harness::execution) struct PtyHandle {
    child: Option<Box<dyn Child + Send + Sync>>,
    pub(super) master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    pub(super) killer: Arc<Mutex<Option<Box<dyn ChildKiller + Send + Sync>>>>,
    pub(super) writer_tx: Option<mpsc::Sender<Vec<u8>>>,
    reader_done: Option<oneshot::Receiver<()>>,
    queries: Arc<Mutex<TerminalQueryModel>>,
    output: Arc<Mutex<CapturedOutput>>,
    pub(super) stopped: Arc<AtomicBool>,
    timeout_ms: Option<u64>,
    #[cfg(unix)]
    pub(super) pgid: Option<i32>,
    #[cfg(windows)]
    pub(super) slave: Option<Box<dyn portable_pty::SlavePty + Send>>,
}

impl PtyHandle {
    pub(super) fn new(parts: PtyParts) -> Self {
        Self {
            child: Some(parts.child),
            master: Arc::new(Mutex::new(Some(parts.master))),
            killer: Arc::new(Mutex::new(Some(parts.killer))),
            writer_tx: Some(parts.writer_tx),
            reader_done: Some(parts.reader_done),
            queries: parts.queries,
            output: parts.output,
            stopped: parts.stopped,
            timeout_ms: parts.timeout_ms,
            #[cfg(unix)]
            pgid: parts.pgid,
            #[cfg(windows)]
            slave: parts.slave,
        }
    }

    /// 非阻塞写入终端输入队列；队列满时立即报错，避免调用方被不读输入的进程挂死。
    pub(in crate::harness::execution) async fn write_stdin(
        &mut self,
        data: &[u8],
    ) -> Result<(), ExecutionEnvironmentError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(ExecutionEnvironmentError::Io(
                INPUT_CHANNEL_CLOSED_MESSAGE.to_owned(),
            ));
        }
        let sender = self.writer_tx.as_ref().ok_or_else(|| {
            ExecutionEnvironmentError::Io(INPUT_CHANNEL_CLOSED_MESSAGE.to_owned())
        })?;
        sender.try_send(data.to_vec()).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => {
                ExecutionEnvironmentError::Io(INPUT_QUEUE_FULL_MESSAGE.to_owned())
            }
            mpsc::error::TrySendError::Closed(_) => {
                ExecutionEnvironmentError::Io(INPUT_CHANNEL_CLOSED_MESSAGE.to_owned())
            }
        })
    }

    /// 调整终端尺寸，并同步查询模型的屏幕尺寸。
    pub(in crate::harness::execution) fn resize(
        &self,
        size: TerminalSize,
    ) -> Result<(), ExecutionEnvironmentError> {
        size.validate()?;
        {
            let guard = self.master.lock().unwrap_or_else(PoisonError::into_inner);
            let master = guard
                .as_ref()
                .ok_or_else(|| ExecutionEnvironmentError::Io("PTY 已关闭".to_owned()))?;
            master
                .resize(super::to_pty_size(size))
                .map_err(super::map_pty_error)?;
        }
        self.queries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .resize(size);
        Ok(())
    }

    /// 等待子进程结束，处理取消、超时、输出排空与资源回收。
    pub(in crate::harness::execution) async fn wait(
        mut self,
        mut cancel: CancelToken,
    ) -> Result<ExecutionOutput, ExecutionEnvironmentError> {
        if *cancel.borrow() {
            self.stop_and_terminate();
            return Err(ExecutionEnvironmentError::Cancelled);
        }
        let Some(child) = self.child.take() else {
            return Err(ExecutionEnvironmentError::Io(
                "PTY 子进程句柄不可用".to_owned(),
            ));
        };
        let (wait_tx, mut wait_rx) = oneshot::channel();
        io::spawn_waiter(child, wait_tx).map_err(super::map_pty_error)?;
        let outcome = await_child(&mut wait_rx, &mut cancel, self.timeout_ms).await;
        let status = match outcome {
            WaitOutcome::Exited(Ok(status)) => status,
            WaitOutcome::Exited(Err(message)) => {
                self.shutdown_transport();
                self.disarm();
                return Err(ExecutionEnvironmentError::Io(message));
            }
            WaitOutcome::ChannelClosed => {
                self.stop_and_terminate();
                self.shutdown_transport();
                return Err(ExecutionEnvironmentError::Io(
                    "PTY 等待线程异常退出".to_owned(),
                ));
            }
            WaitOutcome::Cancelled => {
                self.terminate_and_reap(&mut wait_rx).await;
                return Err(ExecutionEnvironmentError::Cancelled);
            }
            WaitOutcome::TimedOut(limit) => {
                self.terminate_and_reap(&mut wait_rx).await;
                return Err(ExecutionEnvironmentError::Timeout(limit));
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

    async fn terminate_and_reap(&mut self, wait_rx: &mut oneshot::Receiver<WaitResult>) {
        let _ = self.terminate_inner();
        let _ = tokio::time::timeout(Duration::from_millis(REAP_GRACE_MS), &mut *wait_rx).await;
        self.shutdown_transport();
    }

    fn stop_and_terminate(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.terminate_inner();
    }

    async fn drain_output(&mut self) -> String {
        let mut timed_out = false;
        if let Some(done) = self.reader_done.take()
            && tokio::time::timeout(Duration::from_millis(READER_DRAIN_GRACE_MS), done)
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

enum WaitOutcome {
    Exited(WaitResult),
    Cancelled,
    TimedOut(u64),
    ChannelClosed,
}

async fn await_child(
    wait_rx: &mut oneshot::Receiver<WaitResult>,
    cancel: &mut CancelToken,
    timeout_ms: Option<u64>,
) -> WaitOutcome {
    match timeout_ms {
        Some(limit) => tokio::select! {
            _ = cancel.changed() => WaitOutcome::Cancelled,
            result = tokio::time::timeout(
                Duration::from_millis(limit.max(1)),
                &mut *wait_rx,
            ) => match result {
                Err(_) => WaitOutcome::TimedOut(limit),
                Ok(Ok(result)) => WaitOutcome::Exited(result),
                Ok(Err(_)) => WaitOutcome::ChannelClosed,
            }
        },
        None => tokio::select! {
            _ = cancel.changed() => WaitOutcome::Cancelled,
            result = &mut *wait_rx => match result {
                Ok(result) => WaitOutcome::Exited(result),
                Err(_) => WaitOutcome::ChannelClosed,
            }
        },
    }
}
