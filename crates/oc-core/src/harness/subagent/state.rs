//! 后台子代理状态表：内存登记、终态保留裁剪与父会话变更通知。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;
use tokio::time::{Duration, Instant};

use super::types::{
    MAX_RETAINED_SUBAGENTS_PER_PARENT, SubagentError, SubagentSnapshot, SubagentStatus,
    SubagentWorktree,
};

/// 单个后台子代理的登记条目。
pub(crate) struct BackgroundEntry {
    pub(crate) snapshot: SubagentSnapshot,
    pub(crate) cancel_tx: watch::Sender<bool>,
    pub(crate) kill_requested: bool,
}

/// 后台子代理终态更新参数。
pub(crate) struct TerminalUpdate {
    /// 子代理会话标识。
    pub(crate) session_id: String,
    /// 终态状态。
    pub(crate) status: SubagentStatus,
    /// 已消耗模型调用次数。
    pub(crate) model_calls: u32,
    /// 成功时的最终结论。
    pub(crate) final_response: Option<String>,
    /// 失败/取消原因。
    pub(crate) error: Option<String>,
    /// 隔离 worktree 结算结果。
    pub(crate) worktree: Option<SubagentWorktree>,
    /// 进入终态时间（UTC Unix 毫秒）。
    pub(crate) finished_at_ms: u64,
}

/// 后台子代理状态表（单进程内存态）。
#[derive(Default)]
pub(crate) struct BackgroundState {
    entries: BTreeMap<String, BackgroundEntry>,
    changes: BTreeMap<String, watch::Sender<u64>>,
}

impl BackgroundState {
    /// 登记后台子代理并推进父会话变更版本。
    pub(crate) fn insert(&mut self, session_id: String, entry: BackgroundEntry) {
        let parent_session_id = entry.snapshot.parent_session_id.clone();
        self.entries.insert(session_id, entry);
        self.prune_terminal(&parent_session_id);
        self.notify(&parent_session_id);
    }

    /// 将子代理标记为终态并返回最新快照；条目不存在返回 `None`。
    pub(crate) fn update_terminal(&mut self, update: TerminalUpdate) -> Option<SubagentSnapshot> {
        let entry = self.entries.get_mut(&update.session_id)?;
        entry.snapshot.status = update.status;
        entry.snapshot.model_calls = update.model_calls;
        entry.snapshot.final_response = update.final_response;
        entry.snapshot.error = update.error;
        entry.snapshot.worktree = update.worktree;
        entry.snapshot.finished_at_ms = Some(update.finished_at_ms);
        let snapshot = entry.snapshot.clone();
        self.notify(&snapshot.parent_session_id);
        Some(snapshot)
    }

    /// 读取父会话指定子代理快照；`ids` 为空表示该父会话全部后台子代理。
    pub(crate) fn snapshots_for(
        &self,
        parent_session_id: &str,
        ids: &[String],
    ) -> Result<Vec<SubagentSnapshot>, SubagentError> {
        if ids.is_empty() {
            return Ok(self.snapshots_of(parent_session_id));
        }
        ids.iter()
            .map(|id| self.snapshot_of(parent_session_id, id))
            .collect()
    }

    fn snapshot_of(
        &self,
        parent_session_id: &str,
        session_id: &str,
    ) -> Result<SubagentSnapshot, SubagentError> {
        let entry = self
            .entries
            .get(session_id)
            .filter(|entry| entry.snapshot.parent_session_id == parent_session_id)
            .ok_or_else(|| SubagentError::UnknownSubagent(session_id.to_owned()))?;
        Ok(entry.snapshot.clone())
    }

    /// 列出父会话全部后台子代理快照（按启动时间、会话 id 排序）。
    pub(crate) fn snapshots_of(&self, parent_session_id: &str) -> Vec<SubagentSnapshot> {
        let mut snapshots: Vec<SubagentSnapshot> = self
            .entries
            .values()
            .filter(|entry| entry.snapshot.parent_session_id == parent_session_id)
            .map(|entry| entry.snapshot.clone())
            .collect();
        snapshots.sort_by(|left, right| {
            left.started_at_ms
                .cmp(&right.started_at_ms)
                .then_with(|| left.session_id.cmp(&right.session_id))
        });
        snapshots
    }

    /// 指定子代理会话是否仍在运行中。
    pub(crate) fn is_running(&self, session_id: &str) -> bool {
        self.entries
            .get(session_id)
            .is_some_and(|entry| !entry.snapshot.status.is_terminal())
    }

    /// 订阅父会话变更版本；调用方应在读取快照前调用以避免漏掉更新。
    pub(crate) fn subscribe(&mut self, parent_session_id: &str) -> watch::Receiver<u64> {
        self.changes
            .entry(parent_session_id.to_owned())
            .or_insert_with(|| watch::channel(0_u64).0)
            .subscribe()
    }

    /// 请求终止运行中的后台子代理；重复请求、终态或跨父会话返回 false。
    pub(crate) fn request_kill(&mut self, parent_session_id: &str, session_id: &str) -> bool {
        let Some(entry) = self.entries.get_mut(session_id) else {
            return false;
        };
        if entry.snapshot.parent_session_id != parent_session_id
            || entry.snapshot.status.is_terminal()
            || entry.kill_requested
        {
            return false;
        }
        entry.kill_requested = true;
        entry.cancel_tx.send_replace(true);
        true
    }

    fn notify(&self, parent_session_id: &str) {
        if let Some(change_tx) = self.changes.get(parent_session_id) {
            change_tx.send_modify(|version| *version = version.wrapping_add(1));
        }
    }

    fn prune_terminal(&mut self, parent_session_id: &str) {
        let total = self
            .entries
            .values()
            .filter(|entry| entry.snapshot.parent_session_id == parent_session_id)
            .count();
        if total <= MAX_RETAINED_SUBAGENTS_PER_PARENT {
            return;
        }
        let mut terminal: Vec<(u64, String)> = self
            .entries
            .iter()
            .filter(|(_, entry)| {
                entry.snapshot.parent_session_id == parent_session_id
                    && entry.snapshot.status.is_terminal()
            })
            .map(|(id, entry)| (entry.snapshot.started_at_ms, id.clone()))
            .collect();
        terminal.sort();
        let mut excess = total - MAX_RETAINED_SUBAGENTS_PER_PARENT;
        for (_, id) in terminal {
            if excess == 0 {
                break;
            }
            self.entries.remove(&id);
            excess -= 1;
        }
    }
}

/// 等待父会话指定后台子代理进入终态或超时（`wait_ms=0` 立即返回快照）。
///
/// 先订阅父会话变更版本再读取快照，避免漏掉更新；跨父会话或不存在的
/// 子会话由 [`BackgroundState::snapshots_for`] 返回
/// [`SubagentError::UnknownSubagent`]。
pub(crate) async fn wait_for_terminal(
    state: &Arc<Mutex<BackgroundState>>,
    parent_session_id: &str,
    session_ids: &[String],
    wait_ms: u64,
) -> Result<Vec<SubagentSnapshot>, SubagentError> {
    let mut change_rx = {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.subscribe(parent_session_id)
    };
    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    loop {
        let snapshots = {
            let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
            guard.snapshots_for(parent_session_id, session_ids)?
        };
        if wait_ms == 0
            || snapshots
                .iter()
                .all(|snapshot| snapshot.status.is_terminal())
        {
            return Ok(snapshots);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(snapshots);
        }
        if tokio::time::timeout(remaining, change_rx.changed())
            .await
            .is_err()
        {
            let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
            return guard.snapshots_for(parent_session_id, session_ids);
        }
    }
}
