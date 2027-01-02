//! 单个持久终端会话：PTY 句柄、输出缓冲、状态与生命周期操作。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(windows)]
use portable_pty::SlavePty;
use portable_pty::{CommandBuilder, MasterPty, PtyPair};
use tokio::sync::mpsc;

use crate::harness::clock::Clock;
use crate::harness::execution::{TerminalQueryModel, TerminalSize};

use super::super::ring::OutputRing;
use super::super::types::{
    TerminalOutputChunk, TerminalSessionError, TerminalSessionInfo, TerminalSessionStatus,
};
use super::threads;

const READ_QUEUE_CAPACITY: usize = 16;
const MAX_READ_BYTES: usize = 1024 * 1024;

/// 会话启动期构造参数。
pub(super) struct SpawnParts {
    pub(super) id: String,
    pub(super) session_id: Option<String>,
    pub(super) name: String,
    pub(super) program: String,
    pub(super) args: Vec<String>,
    pub(super) cwd: std::path::PathBuf,
    pub(super) size: TerminalSize,
    pub(super) scrollback_bytes: usize,
    pub(super) created_at_ms: u64,
    pub(super) command: CommandBuilder,
    pub(super) clock: Arc<dyn Clock>,
}

/// 会话可变状态（状态、退出码、最近活动时间）。
#[derive(Debug, Clone)]
pub(super) struct SessionStatusState {
    pub(super) status: TerminalSessionStatus,
    pub(super) exit_code: Option<i32>,
    pub(super) updated_at_ms: u64,
}

/// 持久终端会话条目。
pub(super) struct SessionEntry {
    id: String,
    session_id: Option<String>,
    name: String,
    program: String,
    args: Vec<String>,
    cwd: String,
    created_at_ms: u64,
    size: Mutex<TerminalSize>,
    status: Arc<Mutex<SessionStatusState>>,
    ring: Arc<Mutex<OutputRing>>,
    writer: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Option<Box<dyn portable_pty::ChildKiller + Send + Sync>>>,
    queries: Arc<Mutex<TerminalQueryModel>>,
    stopped: Arc<AtomicBool>,
    clock: Arc<dyn Clock>,
    #[cfg(unix)]
    pgid: Option<i32>,
    #[cfg(windows)]
    slave: Mutex<Option<Box<dyn SlavePty + Send>>>,
}

impl SessionEntry {
    /// 打开 PTY、启动子进程并启动读写/等待线程。
    pub(super) fn spawn(parts: SpawnParts) -> Result<Self, TerminalSessionError> {
        let pair = portable_pty::native_pty_system()
            .openpty(threads::to_pty_size(parts.size))
            .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
        let PtyPair { slave, master } = pair;
        let reader = master
            .try_clone_reader()
            .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
        let writer = master
            .take_writer()
            .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
        let child = slave
            .spawn_command(parts.command)
            .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
        #[cfg(unix)]
        let pgid = child
            .process_id()
            .and_then(|process_id| i32::try_from(process_id).ok());
        #[cfg(windows)]
        let slave = Some(slave);
        #[cfg(not(windows))]
        drop(slave);
        let killer = child.clone_killer();
        let stopped = Arc::new(AtomicBool::new(false));
        let (writer_tx, writer_rx) = mpsc::channel::<Vec<u8>>(READ_QUEUE_CAPACITY);
        let queries = Arc::new(Mutex::new(TerminalQueryModel::new(
            parts.size,
            writer_tx.clone(),
            Arc::clone(&stopped),
        )));
        let ring = Arc::new(Mutex::new(OutputRing::new(parts.scrollback_bytes)));
        let status = Arc::new(Mutex::new(SessionStatusState {
            status: TerminalSessionStatus::Running,
            exit_code: None,
            updated_at_ms: parts.created_at_ms,
        }));
        threads::spawn_writer(writer_rx, writer);
        threads::spawn_reader(
            reader,
            Arc::clone(&ring),
            Arc::clone(&queries),
            Arc::clone(&stopped),
        );
        threads::spawn_waiter(child, Arc::clone(&status), Arc::clone(&parts.clock));
        Ok(Self {
            id: parts.id,
            session_id: parts.session_id,
            name: parts.name,
            program: parts.program,
            args: parts.args,
            cwd: parts.cwd.to_string_lossy().into_owned(),
            created_at_ms: parts.created_at_ms,
            size: Mutex::new(parts.size),
            status,
            ring,
            writer: Mutex::new(Some(writer_tx)),
            master: Mutex::new(Some(master)),
            killer: Mutex::new(Some(killer)),
            queries,
            stopped,
            clock: parts.clock,
            #[cfg(unix)]
            pgid,
            #[cfg(windows)]
            slave: Mutex::new(slave),
        })
    }

    /// 当前会话快照。
    pub(super) fn info(&self) -> TerminalSessionInfo {
        let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        let status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        let size = *self.size.lock().unwrap_or_else(PoisonError::into_inner);
        TerminalSessionInfo {
            id: self.id.clone(),
            session_id: self.session_id.clone(),
            name: self.name.clone(),
            program: self.program.clone(),
            args: self.args.clone(),
            cwd: self.cwd.clone(),
            cols: size.cols,
            rows: size.rows,
            status: status.status,
            exit_code: status.exit_code,
            created_at_ms: self.created_at_ms,
            updated_at_ms: status.updated_at_ms,
            total_bytes: ring.total_written(),
            truncated: ring.truncated(),
        }
    }

    /// 写入标准输入；非阻塞，队列满或会话关闭时立即失败。
    pub(super) fn write(&self, data: Vec<u8>) -> Result<(), TerminalSessionError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(TerminalSessionError::Closed(self.id.clone()));
        }
        let guard = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let sender = guard
            .as_ref()
            .ok_or_else(|| TerminalSessionError::Closed(self.id.clone()))?;
        sender.try_send(data).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => TerminalSessionError::InputQueueFull,
            mpsc::error::TrySendError::Closed(_) => TerminalSessionError::Closed(self.id.clone()),
        })?;
        self.touch();
        Ok(())
    }

    /// 读取游标之后的输出与当前状态。
    pub(super) fn read(&self, after_cursor: u64, max_bytes: usize) -> TerminalOutputChunk {
        let max_bytes = max_bytes.clamp(1, MAX_READ_BYTES);
        let (data, next_cursor, total_bytes, truncated) = self
            .ring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .read_after(after_cursor, max_bytes);
        let status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        TerminalOutputChunk {
            data,
            next_cursor,
            total_bytes,
            truncated,
            status: status.status,
            exit_code: status.exit_code,
        }
    }

    /// 调整 PTY 尺寸并同步终端查询模型。
    pub(super) fn resize(&self, size: TerminalSize) -> Result<(), TerminalSessionError> {
        {
            let guard = self.master.lock().unwrap_or_else(PoisonError::into_inner);
            let master = guard
                .as_ref()
                .ok_or_else(|| TerminalSessionError::Closed(self.id.clone()))?;
            master
                .resize(threads::to_pty_size(size))
                .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
        }
        self.queries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .resize(size);
        *self.size.lock().unwrap_or_else(PoisonError::into_inner) = size;
        self.touch();
        Ok(())
    }

    /// 终止会话进程；返回是否由运行态转为终止态。
    pub(super) fn terminate(&self) -> bool {
        self.stopped.store(true, Ordering::Release);
        let was_running = {
            let mut guard = self.status.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.status == TerminalSessionStatus::Running {
                guard.status = TerminalSessionStatus::Terminated;
                guard.updated_at_ms = self.clock.now_ms();
                true
            } else {
                false
            }
        };
        threads::kill_process(
            &self.killer,
            #[cfg(unix)]
            self.pgid,
        );
        was_running
    }

    /// 释放传输资源：关闭输入通道、主从端与终止能力（幂等）。
    pub(super) fn close(&self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let _ = self
            .killer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let _ = self
            .master
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        #[cfg(windows)]
        let _ = self
            .slave
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    fn touch(&self) {
        let mut guard = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        guard.updated_at_ms = self.clock.now_ms();
    }
}

impl Drop for SessionEntry {
    fn drop(&mut self) {
        self.close();
    }
}
