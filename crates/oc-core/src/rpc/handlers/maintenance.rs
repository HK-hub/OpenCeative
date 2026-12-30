//! Core 维护类公共能力：后台任务恢复/补投、worker 租约与 Elicitation 代理访问。

use std::sync::Arc;

use crate::domain::models::OutboxEvent;
use crate::harness::background::BackgroundError;
use crate::harness::cron::CronScheduler;
use crate::harness::lease::WorkerLease;
use crate::harness::mcp::McpElicitationBroker;
use crate::harness::outbox::{OutboxDispatchReport, OutboxDispatcher, OutboxError, OutboxHandler};
use crate::harness::settings::SettingsProvider;

use super::super::service::CoreService;

impl CoreService {
    /// 执行启动期后台任务恢复：把上次进程遗留的 `running` 记录标记为 `interrupted`。
    ///
    /// 返回被标记的中断任务数量；不重新附着原进程，完成通知由
    /// [`deliver_pending_background_tasks`](Self::deliver_pending_background_tasks) 补投。
    pub async fn recover_background_tasks(&self) -> Result<u64, BackgroundError> {
        self.harness.background.recover_interrupted().await
    }

    /// 补投上次进程已终态但未确认送达的后台任务完成通知，返回成功数量。
    pub async fn deliver_pending_background_tasks(&self) -> Result<u64, BackgroundError> {
        self.harness.background.deliver_pending(100).await
    }

    /// 为指定 worker 角色创建进程级租约描述（获取与续约由 worker 执行）。
    pub fn worker_lease(&self, name: &str) -> WorkerLease {
        let settings = self.harness.settings.snapshot();
        WorkerLease::new(
            Arc::clone(&self.repositories.runtime_leases),
            name,
            self.harness.ids.new_id(),
            settings.lease.ttl_ms,
            Arc::clone(&self.harness.clock),
        )
    }

    /// 返回 MCP Elicitation 交互代理（供 RPC 与测试观察挂起请求）。
    pub fn mcp_elicitation_broker(&self) -> Arc<McpElicitationBroker> {
        Arc::clone(&self.mcp_elicitation)
    }

    /// 返回启动 Cron 调度 worker 所需的调度器句柄。
    pub fn cron_scheduler(&self) -> Arc<dyn CronScheduler> {
        Arc::clone(&self.harness.cron)
    }

    /// 订阅经 Outbox 投递的配置变更事件（进程内有界广播，不改变对外 RPC 协议）。
    pub fn subscribe_config_changes(&self) -> tokio::sync::broadcast::Receiver<OutboxEvent> {
        self.config_changes.subscribe()
    }

    /// 手动触发一次 Outbox 投递。
    pub async fn dispatch_outbox_once(&self) -> Result<OutboxDispatchReport, OutboxError> {
        self.outbox.dispatch_once().await
    }

    /// 返回 Outbox 投递器句柄。
    pub fn outbox_dispatcher(&self) -> Arc<dyn OutboxDispatcher> {
        Arc::clone(&self.outbox)
    }

    /// 注册额外 Outbox 处理器。
    pub fn register_outbox_handler(&self, handler: Arc<dyn OutboxHandler>) {
        self.outbox.register_handler(handler);
    }
}
