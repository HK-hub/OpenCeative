//! 进程内 teammate worker 登记表：取消、唤醒与清理。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{Notify, watch};

/// 一个运行中的 teammate worker 句柄。
pub(crate) struct WorkerHandle {
    pub(crate) team_id: String,
    pub(crate) cancel_tx: watch::Sender<bool>,
    pub(crate) wake: Arc<Notify>,
}

/// 共享 worker 登记表；key 为 teammate 会话标识。
pub(crate) type WorkerMap = Arc<Mutex<BTreeMap<String, WorkerHandle>>>;

/// 安全锁定 worker 登记表（忽略中毒标志，避免 panic 扩散）。
pub(crate) fn lock_workers(
    workers: &WorkerMap,
) -> std::sync::MutexGuard<'_, BTreeMap<String, WorkerHandle>> {
    workers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 从登记表移除并返回是否存在。
pub(crate) fn remove_worker(workers: &WorkerMap, session_id: &str) -> bool {
    lock_workers(workers).remove(session_id).is_some()
}
