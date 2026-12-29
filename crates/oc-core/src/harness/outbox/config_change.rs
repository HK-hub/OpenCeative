//! 配置变更通知处理器：把 `config.changed` Outbox 事件广播给进程内订阅者。

use tokio::sync::broadcast;

use crate::domain::models::OutboxEvent;

use super::ports::{OutboxFuture, OutboxHandler};
use super::types::{OUTBOX_TOPIC_CONFIG_CHANGED, OutboxHandlerError};

const CONFIG_CHANGE_CHANNEL_CAPACITY: usize = 64;

/// 配置变更广播器；同时实现 `OutboxHandler` 作为 `config.changed` 的默认消费者。
pub struct ConfigChangeNotifier {
    sender: broadcast::Sender<OutboxEvent>,
}

impl ConfigChangeNotifier {
    /// 创建配置变更广播器（固定有界容量）。
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(CONFIG_CHANGE_CHANNEL_CAPACITY);
        Self { sender }
    }

    /// 订阅配置变更事件；慢订阅者可能收到 `Lagged`，需自行重新解析配置。
    pub fn subscribe(&self) -> broadcast::Receiver<OutboxEvent> {
        self.sender.subscribe()
    }
}

impl Default for ConfigChangeNotifier {
    fn default() -> Self {
        Self::new()
    }
}

impl OutboxHandler for ConfigChangeNotifier {
    fn name(&self) -> &'static str {
        "config-change"
    }

    fn handles(&self, topic: &str) -> bool {
        topic == OUTBOX_TOPIC_CONFIG_CHANGED
    }

    fn handle(&self, event: OutboxEvent) -> OutboxFuture<'_, Result<(), OutboxHandlerError>> {
        Box::pin(async move {
            // 无订阅者时 send 返回 Err，属于正常情况，不影响 Outbox 成功标记。
            let _ = self.sender.send(event);
            Ok(())
        })
    }
}
