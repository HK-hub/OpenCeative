//! Cron 调度端口：应用层与工具只依赖该接口。

use std::future::Future;
use std::pin::Pin;

use super::error::CronError;
use super::types::{
    CronCreateRequest, CronRunNowOutcome, CronSchedule, CronTickReport, CronUpdateRequest,
};

/// Cron 调度异步结果类型。
pub type CronFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 定时任务调度与管理端口。
pub trait CronScheduler: Send + Sync {
    /// 创建绑定到指定会话的定时任务；下一次触发时间按注入时钟计算。
    fn create(&self, request: CronCreateRequest)
    -> CronFuture<'_, Result<CronSchedule, CronError>>;

    /// 列出指定会话的定时任务（按创建顺序）。
    fn list(&self, session_id: &str) -> CronFuture<'_, Result<Vec<CronSchedule>, CronError>>;

    /// 删除指定会话拥有的定时任务；不存在或跨会话返回 `false`。
    fn delete(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<bool, CronError>>;

    /// 暂停指定会话拥有的活跃任务；已暂停返回原任务（幂等），已完成返回 `InvalidState`。
    fn pause(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<CronSchedule, CronError>>;

    /// 恢复指定会话拥有的已暂停任务并从当前时间重新计算下一次触发；已活跃返回原任务（幂等）。
    fn resume(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<CronSchedule, CronError>>;

    /// 更新指定会话拥有的未完成任务并重算下一次触发；已完成任务返回 `InvalidState`。
    fn update(&self, request: CronUpdateRequest)
    -> CronFuture<'_, Result<CronSchedule, CronError>>;

    /// 立即在该任务绑定的会话中执行一次注入 turn（不改变计划时间）。
    fn run_now(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<CronRunNowOutcome, CronError>>;

    /// 将启动前残留的 `running` 运行记录标记为 `interrupted`，返回更新条数。
    fn recover_interrupted(&self) -> CronFuture<'_, Result<u64, CronError>>;

    /// 处理当前全部到期槽位（受并发上限约束），返回本次 tick 统计。
    fn tick(&self) -> CronFuture<'_, Result<CronTickReport, CronError>>;

    /// 返回距离下一个到期槽位或最大休眠间隔的等待毫秒数（至少 1ms）。
    fn next_wake_delay_ms(&self, max_delay_ms: u64) -> CronFuture<'_, Result<u64, CronError>>;

    /// 返回调度变更唤醒信号（可选）；worker 用其在任务变更时立即重算等待。
    fn wake_notify(&self) -> Option<std::sync::Arc<tokio::sync::Notify>> {
        None
    }
}
