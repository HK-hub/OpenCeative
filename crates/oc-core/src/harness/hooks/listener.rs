//! 事件监听器接口与同步/异步适配器。

use std::future::Future;
use std::pin::Pin;

use super::{HookContext, HookOutcome};

/// 监听器异步结果类型。
pub type HookFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 监听器执行模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListenerMode {
    /// 阻塞式：参与本次事件决策（聚合后决定阻断/注入/改写）。
    #[default]
    Blocking,
    /// 后台式：在 Tokio 后台任务中执行，不阻塞主流程且决策不参与聚合。
    Background,
}

/// 可插拔事件监听器端口。
///
/// 实现必须快速返回或显式声明 [`ListenerMode::Background`]；阻塞式监听器
/// 由注册表在预算内并发执行并按注册顺序确定性聚合结果。
pub trait EventListener: Send + Sync {
    /// 监听器名称（日志、遥测与结果前缀）。
    fn name(&self) -> &str;

    /// 执行模式；默认阻塞式。
    fn mode(&self) -> ListenerMode {
        ListenerMode::Blocking
    }

    /// 接收一次事件并返回结果。
    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome>;
}

/// 同步监听器适配器：包装纯函数式回调。
pub struct SyncEventListener<F> {
    name: String,
    mode: ListenerMode,
    handler: F,
}

impl<F> SyncEventListener<F>
where
    F: Fn(&HookContext) -> HookOutcome + Send + Sync,
{
    /// 创建阻塞式同步监听器。
    pub fn new(name: impl Into<String>, handler: F) -> Self {
        Self {
            name: name.into(),
            mode: ListenerMode::Blocking,
            handler,
        }
    }

    /// 改为后台执行模式。
    pub fn background(mut self) -> Self {
        self.mode = ListenerMode::Background;
        self
    }
}

impl<F> EventListener for SyncEventListener<F>
where
    F: Fn(&HookContext) -> HookOutcome + Send + Sync,
{
    fn name(&self) -> &str {
        &self.name
    }

    fn mode(&self) -> ListenerMode {
        self.mode
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let outcome = (self.handler)(context);
        Box::pin(async move { outcome })
    }
}

/// 异步监听器适配器：包装返回 future 的回调。
pub struct AsyncEventListener<F> {
    name: String,
    mode: ListenerMode,
    handler: F,
}

impl<F> AsyncEventListener<F>
where
    F: for<'a> Fn(&'a HookContext) -> HookFuture<'a, HookOutcome> + Send + Sync,
{
    /// 创建阻塞式异步监听器。
    pub fn new(name: impl Into<String>, handler: F) -> Self {
        Self {
            name: name.into(),
            mode: ListenerMode::Blocking,
            handler,
        }
    }

    /// 改为后台执行模式。
    pub fn background(mut self) -> Self {
        self.mode = ListenerMode::Background;
        self
    }
}

impl<F> EventListener for AsyncEventListener<F>
where
    F: for<'a> Fn(&'a HookContext) -> HookFuture<'a, HookOutcome> + Send + Sync,
{
    fn name(&self) -> &str {
        &self.name
    }

    fn mode(&self) -> ListenerMode {
        self.mode
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        (self.handler)(context)
    }
}
