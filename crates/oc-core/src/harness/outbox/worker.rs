//! Outbox 后台 worker：轮询到期事件并在关闭信号到达时退出。

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use crate::harness::lease::WorkerLease;

use super::ports::OutboxDispatcher;

/// 运行 Outbox worker：启动即执行一轮，之后按固定间隔轮询；单轮失败仅记录日志。
pub async fn run_outbox_worker(
    dispatcher: Arc<dyn OutboxDispatcher>,
    poll_interval_ms: u64,
    mut shutdown: watch::Receiver<bool>,
    lease: Option<WorkerLease>,
) {
    let guard = match acquire_lease(lease).await {
        Some(guard) => guard,
        None => return,
    };
    let interval = Duration::from_millis(poll_interval_ms.max(1));
    loop {
        if *shutdown.borrow() {
            break;
        }
        if let Some(guard) = guard.as_ref()
            && !renew_lease(guard).await
        {
            break;
        }
        if let Err(error) = dispatcher.dispatch_once().await {
            tracing::warn!(error = %error, "Outbox 投递轮询失败");
        }
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
        }
    }
    if let Some(guard) = guard.as_ref() {
        guard.release().await;
    }
}

async fn acquire_lease(
    lease: Option<WorkerLease>,
) -> Option<Option<crate::harness::lease::LeaseGuard>> {
    let Some(lease) = lease else {
        return Some(None);
    };
    match lease.try_acquire().await {
        Ok(Some(guard)) => Some(Some(guard)),
        Ok(None) => {
            tracing::info!(lease = %lease.name(), "Outbox worker 租约被其他进程持有，跳过启动");
            None
        }
        Err(error) => {
            tracing::warn!(error = %error, "Outbox worker 获取租约失败，跳过启动");
            None
        }
    }
}

async fn renew_lease(guard: &crate::harness::lease::LeaseGuard) -> bool {
    match guard.renew().await {
        Ok(true) => true,
        Ok(false) => {
            tracing::warn!(lease = %guard.lease().name, "Outbox worker 租约已失效，停止工作");
            false
        }
        Err(error) => {
            tracing::warn!(error = %error, "Outbox worker 续约失败，停止工作");
            false
        }
    }
}
