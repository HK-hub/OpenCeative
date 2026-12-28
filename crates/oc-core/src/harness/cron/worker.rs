//! Cron 调度 worker：启动恢复、按最近到期时间休眠、循环 tick 并响应关闭信号。

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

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
) {
    let poll_interval = poll_interval_ms.max(MIN_WAIT_MS);
    if let Err(error) = scheduler.recover_interrupted().await {
        tracing::warn!(error = %error, "Cron 启动恢复 interrupted 运行失败");
    }
    while !*shutdown.borrow() {
        let delay = match scheduler.next_wake_delay_ms(poll_interval).await {
            Ok(delay) => delay.clamp(MIN_WAIT_MS, poll_interval),
            Err(error) => {
                tracing::warn!(error = %error, "Cron 计算下次唤醒时间失败");
                poll_interval
            }
        };
        if wait_or_shutdown(delay, &mut shutdown).await {
            break;
        }
        match scheduler.tick().await {
            Ok(report) if report.has_more_due => continue,
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %error, "Cron tick 失败，按轮询间隔退避");
                if wait_or_shutdown(poll_interval, &mut shutdown).await {
                    break;
                }
            }
        }
    }
}

async fn wait_or_shutdown(delay_ms: u64, shutdown: &mut watch::Receiver<bool>) -> bool {
    if *shutdown.borrow() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => *shutdown.borrow(),
        changed = shutdown.changed() => changed.is_err() || *shutdown.borrow(),
    }
}
