//! 后台任务管理端口。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::harness::execution::ExecutionEnvironment;

use super::error::BackgroundError;
use super::types::{
    BackgroundCompletion, BackgroundOutput, BackgroundStartRequest, BackgroundTaskSnapshot,
};

/// 后台任务异步结果类型。
pub type BackgroundFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 后台任务管理器端口。
pub trait BackgroundTaskManager: Send + Sync {
    /// 通过已解析的执行环境启动后台任务；达到并发上限时返回 [`BackgroundError::ConcurrencyLimit`]。
    ///
    /// 启动必须经过执行环境的准备与流式启动能力，确保沙箱与 fail-closed 策略
    /// 同样作用于后台进程；后台任务生命周期独立于发起 turn，终止由
    /// [`kill`](Self::kill) 显式控制。
    fn start(
        &self,
        environment: Arc<dyn ExecutionEnvironment>,
        request: BackgroundStartRequest,
    ) -> BackgroundFuture<'_, Result<BackgroundTaskSnapshot, BackgroundError>>;
    /// 列出会话内全部后台任务（按启动时间排序）。
    ///
    /// 合并内存中的运行任务与 SQLite 持久化记录；历史 `interrupted` 任务也会返回。
    fn list(
        &self,
        session_id: &str,
    ) -> BackgroundFuture<'_, Result<Vec<BackgroundTaskSnapshot>, BackgroundError>>;
    /// 从 `offset` 开始读取增量输出；任务不存在返回 `None`。
    ///
    /// 运行中任务读取内存环形缓冲；非 live 任务回退读取持久化终态输出。
    fn output(
        &self,
        id: &str,
        offset: u64,
    ) -> BackgroundFuture<'_, Result<Option<BackgroundOutput>, BackgroundError>>;
    /// 等待任务产生新输出、进入终态或等待超时（`wait_ms` 为 0 时立即返回快照）。
    ///
    /// 任务不存在返回 `None`；收到取消信号不会中断等待（由调用方取消 future）。
    fn wait_output(
        &self,
        id: &str,
        offset: u64,
        wait_ms: u64,
    ) -> BackgroundFuture<'_, Result<Option<BackgroundOutput>, BackgroundError>>;
    /// 等待任务进入终态或超时；任务不存在返回 `None`。
    fn wait_terminal(
        &self,
        id: &str,
        wait_ms: u64,
    ) -> BackgroundFuture<'_, Result<Option<BackgroundTaskSnapshot>, BackgroundError>>;
    /// 终止任务；返回是否找到并发出终止信号（已终态或已请求终止返回 false）。
    fn kill(&self, id: &str) -> bool;
    /// 将上次进程遗留的 `running` 任务标记为 `interrupted`，返回受影响数量。
    fn recover_interrupted(&self) -> BackgroundFuture<'_, Result<u64, BackgroundError>>;
    /// 重新投递上次进程已终态但未确认送达的完成通知，返回成功投递数量。
    fn deliver_pending(&self, limit: u32) -> BackgroundFuture<'_, Result<u64, BackgroundError>>;
}

/// 后台任务完成回灌端口：监视任务在终态持久化后调用。
pub trait BackgroundCompletionSink: Send + Sync {
    /// 处理一次后台任务完成（注入会话消息并在空闲时唤醒 turn）。
    fn on_completed(
        &self,
        completion: BackgroundCompletion,
    ) -> BackgroundFuture<'_, Result<(), BackgroundError>>;
}
