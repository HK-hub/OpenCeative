//! 进程内 teammate worker 登记表：取消、唤醒与清理。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{Notify, oneshot, watch};

use super::requests::{TeamPlanDecision, TeamShutdownOutcome};

/// 一个运行中的 teammate worker 句柄。
pub(crate) struct WorkerHandle {
    pub(crate) team_id: String,
    pub(crate) cancel_tx: watch::Sender<bool>,
    pub(crate) graceful_tx: watch::Sender<bool>,
    pub(crate) wake: Arc<Notify>,
}

/// 共享 worker 登记表；key 为 teammate 会话标识。
pub(crate) type WorkerMap = Arc<Mutex<BTreeMap<String, WorkerHandle>>>;

/// 等待 lead 响应的 shutdown 请求发送端登记表。
pub(crate) type ShutdownWaiterMap =
    Arc<Mutex<BTreeMap<String, oneshot::Sender<TeamShutdownOutcome>>>>;

/// 等待 lead 审批的计划请求发送端登记表。
pub(crate) type PlanWaiterMap = Arc<Mutex<BTreeMap<String, oneshot::Sender<TeamPlanDecision>>>>;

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

/// 目标 teammate 的进程内 worker 是否仍存活。
pub(crate) fn worker_is_alive(workers: &WorkerMap, session_id: &str) -> bool {
    lock_workers(workers).contains_key(session_id)
}

/// 安全锁定 shutdown 等待者登记表。
pub(crate) fn lock_shutdown_waiters(
    waiters: &ShutdownWaiterMap,
) -> std::sync::MutexGuard<'_, BTreeMap<String, oneshot::Sender<TeamShutdownOutcome>>> {
    waiters.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 安全锁定计划等待者登记表。
pub(crate) fn lock_plan_waiters(
    waiters: &PlanWaiterMap,
) -> std::sync::MutexGuard<'_, BTreeMap<String, oneshot::Sender<TeamPlanDecision>>> {
    waiters.lock().unwrap_or_else(PoisonError::into_inner)
}
