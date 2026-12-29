//! Outbox 配置变更处理器：触发重载并收敛失败，不阻塞投递队列。

use std::sync::Arc;

use crate::domain::models::OutboxEvent;
use crate::harness::outbox::{
    OUTBOX_TOPIC_CONFIG_CHANGED, OutboxFuture, OutboxHandler, OutboxHandlerError,
};

use super::ports::SettingsReloader;

/// 将 `config.changed` 事件转换为一次设置重载。
pub(crate) struct ConfigReloadHandler {
    reloader: Arc<dyn SettingsReloader>,
}

impl ConfigReloadHandler {
    pub(crate) fn new(reloader: Arc<dyn SettingsReloader>) -> Self {
        Self { reloader }
    }
}

impl OutboxHandler for ConfigReloadHandler {
    fn name(&self) -> &'static str {
        "config-reload"
    }

    fn handles(&self, topic: &str) -> bool {
        topic == OUTBOX_TOPIC_CONFIG_CHANGED
    }

    fn handle(&self, _event: OutboxEvent) -> OutboxFuture<'_, Result<(), OutboxHandlerError>> {
        Box::pin(async move {
            // 失败已在重载器内写入状态/指标并保留上一代设置；这里返回成功避免
            // Outbox 重投风暴与重复广播。手动重试由 CoreService::reload_settings 提供。
            let _ = self.reloader.reload().await;
            Ok(())
        })
    }
}
