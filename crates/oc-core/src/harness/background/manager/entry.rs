//! 后台任务内存条目：运行态快照与终态收敛逻辑。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;

use super::super::buffer::OutputBuffer;
use super::super::types::{BackgroundStatus, BackgroundTaskSnapshot};

/// 管理器持有的单个后台任务内存条目。
pub(super) struct TaskEntry {
    pub(super) session_id: String,
    pub(super) command: String,
    pub(super) status: BackgroundStatus,
    pub(super) exit_code: Option<i32>,
    pub(super) started_at_ms: u64,
    pub(super) finished_at_ms: Option<u64>,
    pub(super) buffer: Arc<Mutex<OutputBuffer>>,
    /// 输出或状态变化时递增版本，用于唤醒 `wait_output`。
    pub(super) change_tx: watch::Sender<u64>,
    /// 终止信号：`true` 表示请求 kill。
    pub(super) kill_tx: watch::Sender<bool>,
    pub(super) kill_requested: bool,
}

impl TaskEntry {
    /// 以运行中初始状态创建条目。
    pub(super) fn new(
        snapshot: &BackgroundTaskSnapshot,
        buffer: Arc<Mutex<OutputBuffer>>,
        change_tx: watch::Sender<u64>,
        kill_tx: watch::Sender<bool>,
    ) -> Self {
        Self {
            session_id: snapshot.session_id.clone(),
            command: snapshot.command.clone(),
            status: BackgroundStatus::Running,
            exit_code: None,
            started_at_ms: snapshot.started_at_ms,
            finished_at_ms: None,
            buffer,
            change_tx,
            kill_tx,
            kill_requested: false,
        }
    }

    /// 基于条目状态与给定输出统计构造快照。
    pub(super) fn base_snapshot(
        &self,
        id: &str,
        total_bytes: u64,
        output_truncated: bool,
    ) -> BackgroundTaskSnapshot {
        BackgroundTaskSnapshot {
            id: id.to_owned(),
            session_id: self.session_id.clone(),
            command: self.command.clone(),
            status: self.status,
            exit_code: self.exit_code,
            started_at_ms: self.started_at_ms,
            finished_at_ms: self.finished_at_ms,
            total_bytes,
            output_truncated,
        }
    }

    /// 读取环形缓冲当前统计并构造快照。
    pub(super) fn snapshot(&self, id: &str) -> BackgroundTaskSnapshot {
        let (total_bytes, output_truncated) = self
            .buffer
            .lock()
            .map(|buffer| (buffer.total(), buffer.truncated()))
            .unwrap_or((0, false));
        self.base_snapshot(id, total_bytes, output_truncated)
    }
}

/// 进程退出/终止后的状态与退出码。
pub(super) struct ExitOutcome {
    pub(super) status: BackgroundStatus,
    pub(super) exit_code: Option<i32>,
}

/// 将内存条目收敛为终态并返回 `(快照, 保留的尾部原始字节)`。
pub(super) fn finalize_entry(
    tasks: &Mutex<BTreeMap<String, TaskEntry>>,
    id: &str,
    outcome: &ExitOutcome,
    finished_at_ms: u64,
) -> Option<(BackgroundTaskSnapshot, Vec<u8>)> {
    let mut guard = tasks.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = guard.get_mut(id)?;
    entry.status = outcome.status;
    entry.exit_code = outcome.exit_code;
    entry.finished_at_ms = Some(finished_at_ms);
    let (bytes, total, truncated) = entry
        .buffer
        .lock()
        .map(|buffer| (buffer.snapshot_bytes(), buffer.total(), buffer.truncated()))
        .unwrap_or_default();
    let snapshot = entry.base_snapshot(id, total, truncated);
    Some((snapshot, bytes))
}
