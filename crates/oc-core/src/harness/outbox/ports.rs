//! Outbox 投递端口：主题处理器与分发器。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::domain::models::OutboxEvent;

use super::error::OutboxError;
use super::types::{OutboxDispatchReport, OutboxHandlerError};

/// Outbox 异步结果类型。
pub type OutboxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Outbox 事件处理器；同一事件可注册多个处理器，必须幂等（投递语义为 at-least-once）。
pub trait OutboxHandler: Send + Sync {
    /// 处理器名称（遥测与日志用）。
    fn name(&self) -> &'static str;
    /// 是否处理该主题。
    fn handles(&self, topic: &str) -> bool;
    /// 处理事件；返回错误时按退避策略重试直至死信。
    fn handle(&self, event: OutboxEvent) -> OutboxFuture<'_, Result<(), OutboxHandlerError>>;
}

/// Outbox 分发器端口。
pub trait OutboxDispatcher: Send + Sync {
    /// 注册（或追加）一个主题处理器。
    fn register_handler(&self, handler: Arc<dyn OutboxHandler>);
    /// 执行一轮批处理：读取到期事件、投递、写回成功/重试/死信状态。
    fn dispatch_once(&self) -> OutboxFuture<'_, Result<OutboxDispatchReport, OutboxError>>;
}
