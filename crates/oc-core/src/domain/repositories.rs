//! 仓储接口（Ports）：应用层只依赖这些 trait 访问持久化。
//!
//! 全部 SQL/ORM 调用只允许出现在 `infrastructure::persistence::repositories`
//! 及其 mapper 中；这里只声明异步接口与 DTO。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use oc_protocol::{
    Compaction, ControllerClaimResult, ControllerMutationResult, CreateSessionParams, Event,
    EventKind, ListEventsResult, MessageNode, Project, Session,
};
use serde_json::Value;

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite,
};
use crate::domain::error::StoreError;
use crate::domain::models::{
    ApprovalRecord, ApprovalResolution, CostQuery, MessageDraft, ModelCallRecord, OutboxEvent,
    RunSnapshot, SpillRef,
};
use crate::harness::cron::{
    CronDraft, CronRun, CronRunFinish, CronRunStart, CronSchedule, CronScheduleTransition,
};
use crate::harness::memory::{MemoryRetriever, MemoryStore};
use crate::harness::provider::CostSummary;
use crate::harness::tasks::{TaskDraft, TaskItem, TaskStatus};
use crate::harness::team::{
    Team, TeamDraft, TeamMember, TeamMemberDraft, TeamMemberInsert, TeamMemberStatus,
    TeamMembership, TeamMessage, TeamMessageDraft,
};

/// 仓储端口异步结果类型。
pub type RepoFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 项目仓储接口。
pub trait ProjectRepository: Send + Sync {
    /// 注册或复用已存在项目目录。
    fn add_project(
        &self,
        path: String,
        name: String,
    ) -> RepoFuture<'_, Result<Project, StoreError>>;
    /// 列出全部项目。
    fn list_projects(&self) -> RepoFuture<'_, Result<Vec<Project>, StoreError>>;
}

/// 会话仓储接口。
pub trait SessionRepository: Send + Sync {
    /// 创建会话并追加 `SessionCreated` 事件。
    fn create_session(
        &self,
        params: CreateSessionParams,
    ) -> RepoFuture<'_, Result<Session, StoreError>>;
    /// 在父会话下创建子代理会话：继承项目、工作目录与 controller 归属，委派深度加 1。
    ///
    /// 父会话不存在返回 [`StoreError::SessionNotFound`]；深度溢出返回
    /// [`StoreError::InvalidData`]。
    fn create_subagent_session(
        &self,
        parent_session_id: &str,
        title: String,
    ) -> RepoFuture<'_, Result<Session, StoreError>>;
    /// 按标识读取会话。
    fn get_session(&self, session_id: &str) -> RepoFuture<'_, Result<Option<Session>, StoreError>>;
    /// 列出全部会话。
    fn list_sessions(&self) -> RepoFuture<'_, Result<Vec<Session>, StoreError>>;
    /// 统计会话数量。
    fn session_count(&self) -> RepoFuture<'_, Result<u64, StoreError>>;
}

/// Controller 租约仓储接口。
pub trait ControllerLeaseRepository: Send + Sync {
    /// 申请会话唯一 active controller 租约。
    fn claim_controller(
        &self,
        session_id: &str,
        client_id: &str,
    ) -> RepoFuture<'_, Result<ControllerClaimResult, StoreError>>;
    /// 释放 controller 租约。
    fn release_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<ControllerMutationResult, StoreError>>;
    /// 移交 controller 租约。
    fn transfer_controller(
        &self,
        session_id: &str,
        from_client_id: &str,
        to_client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<ControllerMutationResult, StoreError>>;
    /// 校验调用方是否持有有效租约。
    fn validate_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
}

/// 消息仓储接口。
pub trait MessageRepository: Send + Sync {
    /// 追加一条消息。
    fn append_message(
        &self,
        draft: MessageDraft,
    ) -> RepoFuture<'_, Result<MessageNode, StoreError>>;
    /// 按写入顺序读取会话全部消息。
    fn list_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>>;
}

/// 事件仓储接口（只追加）。
pub trait EventRepository: Send + Sync {
    /// 追加一条会话事件并分配会话内序号。
    fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> RepoFuture<'_, Result<Event, StoreError>>;
    /// 读取游标之后的事件页。
    fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: u32,
    ) -> RepoFuture<'_, Result<ListEventsResult, StoreError>>;
}

/// 压缩记录仓储接口。
pub trait CompactionRepository: Send + Sync {
    /// 追加压缩记录与 `ContextCompacted` 事件。
    fn append_compaction(
        &self,
        session_id: &str,
        compaction: Compaction,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 读取最近一次压缩。
    fn latest_compaction(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<Compaction>, StoreError>>;
}

/// 配置中心仓储接口；SQLite 等适配器通过 mapper 实现。
pub trait ConfigRepository: Send + Sync {
    /// 读取配置定义。
    fn get_definition(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigDefinition>, ConfigError>>;
    /// 按分类/标签列出配置定义。
    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> RepoFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>>;
    /// 读取单个作用域覆盖值。
    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigValue>, ConfigError>>;
    /// 列出某个键的全部作用域覆盖值。
    fn list_values(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>>;
    /// 写入覆盖值、历史与 `config.changed` Outbox（同一事务）。
    fn set_value(&self, write: ConfigWrite) -> RepoFuture<'_, Result<ConfigValue, ConfigError>>;
    /// 删除覆盖值、写历史与 Outbox（同一事务）。
    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<bool, ConfigError>>;
    /// 查询配置变更历史。
    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>>;
}

/// 运行快照仓储接口。
pub trait RunSnapshotRepository: Send + Sync {
    /// 保存或覆盖运行快照。
    fn save(&self, snapshot: RunSnapshot) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 按 run 标识读取快照。
    fn load(&self, run_id: &str) -> RepoFuture<'_, Result<Option<RunSnapshot>, StoreError>>;
    /// 列出尚未进入终态的快照。
    fn list_incomplete(&self) -> RepoFuture<'_, Result<Vec<RunSnapshot>, StoreError>>;
}

/// 工具结果溢出仓储接口。
pub trait SpillRepository: Send + Sync {
    /// 保存完整输出并返回引用。
    fn save(
        &self,
        session_id: Option<&str>,
        tool_name: &str,
        content: String,
    ) -> RepoFuture<'_, Result<SpillRef, StoreError>>;
    /// 按引用读取完整输出。
    fn load(&self, id: &str) -> RepoFuture<'_, Result<Option<String>, StoreError>>;
}

/// Outbox 仓储接口。
pub trait OutboxRepository: Send + Sync {
    /// 读取未投递事件。
    fn list_pending(&self, limit: u32) -> RepoFuture<'_, Result<Vec<OutboxEvent>, StoreError>>;
    /// 标记事件已投递。
    fn mark_dispatched(&self, id: i64) -> RepoFuture<'_, Result<(), StoreError>>;
}

/// 审批记录仓储接口。
pub trait ApprovalRepository: Send + Sync {
    /// 写入待审批记录。
    fn create_pending(&self, record: ApprovalRecord) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 按会话与标识解析审批决定。
    fn resolve(
        &self,
        session_id: &str,
        approval_id: &str,
        decision: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<ApprovalResolution, StoreError>>;
    /// 将所有过期未决审批标记为拒绝/过期。
    fn expire_pending(&self, now_ms: u64) -> RepoFuture<'_, Result<Vec<String>, StoreError>>;
    /// 读取当前待审批记录。
    fn list_pending(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<ApprovalRecord>, StoreError>>;
}

/// 模型调用账单仓储接口。
pub trait ModelCallRepository: Send + Sync {
    /// 追加一条模型调用账单；账单只追加不改写。
    fn record(&self, record: ModelCallRecord) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 按过滤条件汇总模型调用成本。
    fn summary(&self, query: CostQuery) -> RepoFuture<'_, Result<CostSummary, StoreError>>;
    /// 按写入顺序列出单个会话的账单明细。
    fn list_by_session(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<ModelCallRecord>, StoreError>>;
}

/// 会话任务仓储接口（s12 任务板）。
pub trait TaskRepository: Send + Sync {
    /// 在会话内创建任务（初始状态 `pending`）。
    fn create(
        &self,
        session_id: &str,
        draft: TaskDraft,
    ) -> RepoFuture<'_, Result<TaskItem, StoreError>>;
    /// 读取会话内单个任务。
    fn get(
        &self,
        session_id: &str,
        id: &str,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>>;
    /// 列出会话全部任务（按创建顺序）。
    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<TaskItem>, StoreError>>;
    /// 更新任务状态；任务不存在返回 `None`。
    fn update_status(
        &self,
        session_id: &str,
        id: &str,
        status: TaskStatus,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>>;
}

/// 定时任务仓储接口（s14 Cron Scheduler）。
pub trait CronRepository: Send + Sync {
    /// 在活跃任务未达到 `max_active` 时原子创建调度，否则返回 `None`。
    fn create_schedule(
        &self,
        draft: CronDraft,
        max_active: u64,
    ) -> RepoFuture<'_, Result<Option<CronSchedule>, StoreError>>;
    /// 按创建顺序列出指定会话的调度。
    fn list_schedules(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<CronSchedule>, StoreError>>;
    /// 按标识读取调度。
    fn get_schedule(&self, id: &str) -> RepoFuture<'_, Result<Option<CronSchedule>, StoreError>>;
    /// 删除指定会话拥有的调度（级联删除运行历史）；返回是否存在并删除。
    fn delete_schedule(
        &self,
        session_id: &str,
        id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 统计当前活跃调度数。
    fn count_active_schedules(&self) -> RepoFuture<'_, Result<u64, StoreError>>;
    /// 按触发时间升序列出到期活跃调度，最多返回 `limit` 条。
    fn list_due_schedules(
        &self,
        now_ms: u64,
        limit: usize,
    ) -> RepoFuture<'_, Result<Vec<CronSchedule>, StoreError>>;
    /// 返回最近一个活跃调度的触发时间。
    fn next_scheduled_at_ms(&self) -> RepoFuture<'_, Result<Option<u64>, StoreError>>;
    /// 把已超过 TTL 的活跃调度标记为完成/过期，返回更新条数。
    fn expire_schedules(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>>;
    /// 以 `expected_next_run_at_ms` 为 CAS 条件推进调度并插入 `running` 运行记录。
    fn claim_due(
        &self,
        transition: CronScheduleTransition,
        run: CronRunStart,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 事务内完成运行记录并回写调度最近结果与统计。
    fn finish_run(&self, finish: CronRunFinish) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 将残留 `running` 运行记录标记为 `interrupted`，返回更新条数。
    fn mark_interrupted_runs(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>>;
    /// 按开始时间倒序列出一个调度的运行历史。
    fn list_runs(
        &self,
        schedule_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<CronRun>, StoreError>>;
}

/// Agent Teams 仓储接口（s15 团队、成员与邮箱）。
pub trait TeamRepository: Send + Sync {
    /// 幂等地确保 lead 会话的团队存在；已存在时返回现有团队。
    fn ensure_team(&self, draft: TeamDraft) -> RepoFuture<'_, Result<Team, StoreError>>;
    /// 按 lead 会话标识读取团队。
    fn get_team(&self, lead_session_id: &str) -> RepoFuture<'_, Result<Option<Team>, StoreError>>;
    /// 解析会话所属团队及成员身份（lead 的 `member` 为 `None`）。
    fn find_membership(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<TeamMembership>, StoreError>>;
    /// 在人数上限内创建成员，并原子检查团队内名称唯一。
    fn create_member(
        &self,
        draft: TeamMemberDraft,
        max_members: usize,
    ) -> RepoFuture<'_, Result<TeamMemberInsert, StoreError>>;
    /// 按加入顺序列出团队成员。
    fn list_members(&self, team_id: &str) -> RepoFuture<'_, Result<Vec<TeamMember>, StoreError>>;
    /// 按名称读取团队成员。
    fn get_member_by_name(
        &self,
        team_id: &str,
        name: &str,
    ) -> RepoFuture<'_, Result<Option<TeamMember>, StoreError>>;
    /// 更新成员生命周期状态；成员不存在返回 `false`。
    fn update_member_status(
        &self,
        session_id: &str,
        status: TeamMemberStatus,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 事务内批量入队邮箱消息。
    fn enqueue_messages(
        &self,
        drafts: Vec<TeamMessageDraft>,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>>;
    /// 原子领取并标记投递时间；并发调用不会重复领取同一条待处理消息。
    fn claim_pending_messages(
        &self,
        recipient_session_id: &str,
        limit: u32,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>>;
    /// 按入队顺序列出一个团队的邮箱消息（审计/测试）。
    fn list_messages(
        &self,
        team_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>>;
}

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
    /// 会话任务仓储（s12 任务板）。
    pub tasks: Arc<dyn TaskRepository>,
    /// 定时任务仓储（s14 Cron Scheduler）。
    pub cron: Arc<dyn CronRepository>,
    /// Agent Teams 仓储（s15 团队、成员与邮箱）。
    pub team: Arc<dyn TeamRepository>,
    /// 模型调用账单仓储。
    pub model_calls: Arc<dyn ModelCallRepository>,
    /// 长期记忆写入仓储。
    pub memories: Arc<dyn MemoryStore>,
    /// 长期记忆检索端口。
    pub memory_retriever: Arc<dyn MemoryRetriever>,
}
