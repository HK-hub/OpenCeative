//! 仓储集合：由组合根装配，应用层按需注入单个接口或整体使用。

use std::sync::Arc;

use crate::domain::repositories::{
    ApprovalRepository, BackgroundTaskRepository, CompactionRepository, ConfigRepository,
    ControllerLeaseRepository, CronRepository, EventRepository, EventTriggerRepository,
    GoalRepository, MessageRepository, ModelCallRepository, OutboxRepository, ProjectRepository,
    Projection, QuestionRepository, RunSnapshotRepository, RuntimeLeaseRepository,
    SessionCheckpointRepository, SessionInboxRepository, SessionLogRepository, SessionRepository,
    SessionRunnerRepository, SessionSummaryRepository, SessionTodoRepository, SpillRepository,
    TaskRepository, TeamRepository, TeamRequestRepository, UnitOfWorkFactory, WorktreeRepository,
};
use crate::harness::memory::{MemoryRetriever, MemoryStore};

/// 仓储集合：由组合根装配，应用层按需注入单个接口或整体使用。
#[derive(Clone)]
pub struct Repositories {
    /// 项目仓储。
    pub projects: Arc<dyn ProjectRepository>,
    /// 会话仓储。
    pub sessions: Arc<dyn SessionRepository>,
    /// Controller 租约仓储。
    pub controllers: Arc<dyn ControllerLeaseRepository>,
    /// 消息仓储。
    pub messages: Arc<dyn MessageRepository>,
    /// 会话事件日志仓储（事件溯源消息日志与 derive_messages 投影）。
    pub session_log: Arc<dyn SessionLogRepository>,
    /// 事件仓储。
    pub events: Arc<dyn EventRepository>,
    /// 压缩仓储。
    pub compactions: Arc<dyn CompactionRepository>,
    /// 配置中心仓储。
    pub configs: Arc<dyn ConfigRepository>,
    /// 运行快照仓储。
    pub run_snapshots: Arc<dyn RunSnapshotRepository>,
    /// 溢出内容仓储。
    pub spills: Arc<dyn SpillRepository>,
    /// Outbox 仓储。
    pub outbox: Arc<dyn OutboxRepository>,
    /// 审批记录仓储。
    pub approvals: Arc<dyn ApprovalRepository>,
    /// 用户问题组仓储。
    pub questions: Arc<dyn QuestionRepository>,
    /// 会话任务仓储（s12 任务板）。
    pub tasks: Arc<dyn TaskRepository>,
    /// 会话待办清单仓储。
    pub todos: Arc<dyn SessionTodoRepository>,
    /// 会话目标仓储。
    pub goals: Arc<dyn GoalRepository>,
    /// 后台任务持久化仓储（s13 补全）。
    pub background_tasks: Arc<dyn BackgroundTaskRepository>,
    /// Worktree 注册表仓储（s18 任务级隔离）。
    pub worktrees: Arc<dyn WorktreeRepository>,
    /// 定时任务仓储（s14 Cron Scheduler）。
    pub cron: Arc<dyn CronRepository>,
    /// Agent Teams 仓储（s15 团队、成员与邮箱）。
    pub team: Arc<dyn TeamRepository>,
    /// Agent Teams 协议请求仓储（s16 shutdown/plan approval）。
    pub team_requests: Arc<dyn TeamRequestRepository>,
    /// 模型调用账单仓储。
    pub model_calls: Arc<dyn ModelCallRepository>,
    /// 长期记忆写入仓储。
    pub memories: Arc<dyn MemoryStore>,
    /// 长期记忆检索端口。
    pub memory_retriever: Arc<dyn MemoryRetriever>,
    /// 跨仓储事务单元工厂（H5 UnitOfWork）。
    pub unit_of_work: Arc<dyn UnitOfWorkFactory>,
    /// 会话摘要检查点仓储（H5 Projection）。
    pub session_summaries: Arc<dyn SessionSummaryRepository>,
    /// 会话摘要投影端口（可增量应用与从事件日志重建）。
    pub session_summary_projection: Arc<dyn Projection>,
    /// 运行时租约仓储（多进程 worker 互斥）。
    pub runtime_leases: Arc<dyn RuntimeLeaseRepository>,
    /// 会话消息队列（Inbox）仓储。
    pub inbox: Arc<dyn SessionInboxRepository>,
    /// 会话检查点仓储。
    pub checkpoints: Arc<dyn SessionCheckpointRepository>,
    /// 会话唤醒 doorbell 仓储。
    pub session_runner: Arc<dyn SessionRunnerRepository>,
    /// 事件触发任务仓储。
    pub event_triggers: Arc<dyn EventTriggerRepository>,
}
