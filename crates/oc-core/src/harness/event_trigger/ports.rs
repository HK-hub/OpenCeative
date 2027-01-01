//! 事件触发服务端口。

use std::future::Future;
use std::pin::Pin;

use super::types::{EventTrigger, EventTriggerCreateRequest, EventTriggerError};

/// 事件触发异步结果类型。
pub type EventTriggerFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 事件触发管理端口：创建/列出/删除规则，并在 Hook 事件到达时分发。
pub trait EventTriggerService: Send + Sync {
    /// 创建事件触发规则。
    fn create(
        &self,
        request: EventTriggerCreateRequest,
    ) -> EventTriggerFuture<'_, Result<EventTrigger, EventTriggerError>>;
    /// 列出会话内的事件触发规则。
    fn list(
        &self,
        session_id: &str,
    ) -> EventTriggerFuture<'_, Result<Vec<EventTrigger>, EventTriggerError>>;
    /// 删除事件触发规则。
    fn delete(
        &self,
        session_id: &str,
        trigger_id: &str,
    ) -> EventTriggerFuture<'_, Result<bool, EventTriggerError>>;
    /// 处理一次 Hook 事件，返回本次实际触发次数。
    fn dispatch_event(
        &self,
        session_id: &str,
        event_name: &str,
    ) -> EventTriggerFuture<'_, Result<usize, EventTriggerError>>;
}
