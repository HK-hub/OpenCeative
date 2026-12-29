//! Outbox 后台 worker：轮询到期事件并在关闭信号到达时退出。

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use super::ports::OutboxDispatcher;

/// 运行 Outbox worker：启动即执行一轮，之后按固定间隔轮询；单轮失败仅记录日志。
pub async fn run_outbox_worker(
    dispatcher: Arc<dyn OutboxDispatcher>,
    poll_interval_ms: u64,
    mut shutdown: watch::Receiver<bool>,
) {
    let interval = Duration::from_millis(poll_interval_ms.max(1));
    loop {
        if *shutdown.borrow() {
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
}
