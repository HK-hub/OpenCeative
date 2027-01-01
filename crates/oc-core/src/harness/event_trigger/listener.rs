//! Hook 事件监听器：把 Hook 事件转发给事件触发服务（后台执行，不阻塞主流程）。

use std::sync::Arc;

use crate::harness::hooks::{EventListener, HookContext, HookFuture, HookOutcome, ListenerMode};

use super::ports::EventTriggerService;

const LISTENER_NAME: &str = "event-triggers";

/// 事件触发监听器；以后台模式运行，失败仅告警不影响主流程。
pub struct EventTriggerListener {
    service: Arc<dyn EventTriggerService>,
}

impl EventTriggerListener {
    /// 使用事件触发服务创建监听器。
    pub fn new(service: Arc<dyn EventTriggerService>) -> Self {
        Self { service }
    }
}

impl EventListener for EventTriggerListener {
    fn name(&self) -> &str {
        LISTENER_NAME
    }

    fn mode(&self) -> ListenerMode {
        ListenerMode::Background
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let session_id = context.scope().session_id().to_owned();
        let event_name = context.event().as_str().to_owned();
        Box::pin(async move {
            if let Err(error) = self.service.dispatch_event(&session_id, &event_name).await {
                tracing::warn!(
                    error = %error,
                    session_id = %session_id,
                    event = %event_name,
                    "事件触发分发失败"
                );
            }
            HookOutcome::continue_()
        })
    }
}
