//! Cron 调度 worker：启动恢复、按最近到期时间休眠、循环 tick 并响应关闭信号。

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use crate::harness::lease::WorkerLease;

use super::ports::CronScheduler;

const MIN_WAIT_MS: u64 = 1;

/// 运行 Cron 调度 worker，直到收到 `shutdown=true` 或关闭通道被释放。
///
/// 启动时先把遗留 `running` 运行记录标记为 `interrupted`；每轮按
/// `min(poll_interval_ms, next_due - now)` 休眠。若一次 tick 后仍有到期
/// 槽位，立即继续下一轮；tick 失败时记录日志并按轮询间隔退避，避免忙循环。
pub async fn run_cron_worker(
    scheduler: Arc<dyn CronScheduler>,
    poll_interval_ms: u64,
    mut shutdown: watch::Receiver<bool>,
    lease: Option<WorkerLease>,
) {
    let poll_interval = poll_interval_ms.max(MIN_WAIT_MS);
    let guard = match acquire_lease(lease).await {
        Some(guard) => guard,
        None => return,
    };
    if let Err(error) = scheduler.recover_interrupted().await {
        tracing::warn!(error = %error, "Cron 启动恢复 interrupted 运行失败");
    }
    let wake = scheduler.wake_notify();
    while !*shutdown.borrow() {
        let delay = match scheduler.next_wake_delay_ms(poll_interval).await {
            Ok(delay) => delay.clamp(MIN_WAIT_MS, poll_interval),
            Err(error) => {
                tracing::warn!(error = %error, "Cron 计算下次唤醒时间失败");
                poll_interval
            }
        };
        if wait_or_shutdown(delay, &mut shutdown, wake.as_deref()).await {
            break;
        }
        if let Some(guard) = guard.as_ref()
            && !renew_lease(guard).await
        {
            break;
        }
        match scheduler.tick().await {
            Ok(report) if report.has_more_due => continue,
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %error, "Cron tick 失败，按轮询间隔退避");
                if wait_or_shutdown(poll_interval, &mut shutdown, wake.as_deref()).await {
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
            tracing::info!(lease = %lease.name(), "Cron worker 租约被其他进程持有，跳过本轮启动");
            None
        }
        Err(error) => {
            tracing::warn!(error = %error, "Cron worker 获取租约失败，跳过本轮启动");
            None
        }
    }
}

async fn renew_lease(guard: &crate::harness::lease::LeaseGuard) -> bool {
    match guard.renew().await {
        Ok(true) => true,
        Ok(false) => {
            tracing::warn!(lease = %guard.lease().name, "Cron worker 租约已失效，停止工作");
            false
        }
        Err(error) => {
            tracing::warn!(error = %error, "Cron worker 续约失败，停止工作");
            false
        }
    }
}

async fn wait_or_shutdown(
    delay_ms: u64,
    shutdown: &mut watch::Receiver<bool>,
    wake: Option<&tokio::sync::Notify>,
) -> bool {
    if *shutdown.borrow() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => *shutdown.borrow(),
        changed = shutdown.changed() => changed.is_err() || *shutdown.borrow(),
        _ = wake_or_pending(wake) => false,
    }
}

async fn wake_or_pending(wake: Option<&tokio::sync::Notify>) {
    match wake {
        Some(notify) => notify.notified().await,
        None => std::future::pending::<()>().await,
    }
}
