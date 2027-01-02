//! 仓储接口（Ports）：应用层只依赖这些 trait 访问持久化。
//!
//! 全部 SQL/ORM 调用只允许出现在 `infrastructure::persistence::repositories`
//! 及其 mapper 中；这里只声明异步接口与 DTO。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::{
    Compaction, ControllerClaimResult, ControllerMutationResult, CreateSessionParams, Event,
    EventKind, ListEventsResult, MessageNode, Project, Session,
};
use serde_json::Value;

use crate::domain::error::StoreError;
use crate::domain::models::{
    ApprovalRecord, ApprovalResolution, CostQuery, MessageDraft, ModelCallRecord, OutboxEvent,
    RunSnapshot, SpillRef,
};
use crate::harness::cron::{
    CronDraft, CronRun, CronRunFinish, CronRunStart, CronSchedule, CronScheduleTransition,
};
use crate::harness::provider::CostSummary;
mod background;
mod checkpoint;
mod config;
mod event_trigger;
mod fork;
mod goal;
mod inbox;
mod lease;
mod projection;
mod question;
mod registry;
mod session_log;
mod session_runner;
mod task;
mod team;
mod todo;
mod unit_of_work;
mod worktree;

pub use background::BackgroundTaskRepository;
pub use checkpoint::{
    CheckpointDraft, CheckpointRecord, CheckpointRestoreDraft, CheckpointRestoreRecord,
    CheckpointRestoreStatus, SessionCheckpointRepository,
};
pub use config::ConfigRepository;
pub use event_trigger::EventTriggerRepository;
pub use fork::{ForkCheckpointPlan, ForkMessageCopy, ForkSessionPlan};
pub use goal::GoalRepository;
pub use inbox::{
    InboxDelivery, InboxEnqueue, InboxEnqueueOutcome, InboxItem, InboxPause, InboxPauseReason,
    InboxPriority, InboxStatus, SessionInboxRepository,
};
pub use lease::{RuntimeLease, RuntimeLeaseRepository};
pub use projection::{Projection, SessionSummaryRepository};
pub use question::{QuestionRepository, QuestionTransition};
pub use registry::Repositories;
pub use session_log::SessionLogRepository;
pub use session_runner::{SessionRunnerRepository, WakeSource};
pub use task::TaskRepository;
pub use team::{TeamRepository, TeamRequestRepository};
pub use todo::SessionTodoRepository;
pub use unit_of_work::{CommitReceipt, UnitOfWork, UnitOfWorkFactory, with_unit_of_work};
pub use worktree::WorktreeRepository;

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
    /// 按已确认计划在单一事务内创建分叉会话、消息、待办、worktree 与基线检查点。
    fn fork_session(&self, plan: ForkSessionPlan) -> RepoFuture<'_, Result<Session, StoreError>>;
    /// 按标识读取会话。
    /// 已软删除会话返回 `None`。
    fn get_session(&self, session_id: &str) -> RepoFuture<'_, Result<Option<Session>, StoreError>>;
    /// 列出全部未删除会话（包含已归档会话）。
    fn list_sessions(&self) -> RepoFuture<'_, Result<Vec<Session>, StoreError>>;
    /// 统计会话数量。
    fn session_count(&self) -> RepoFuture<'_, Result<u64, StoreError>>;
    /// 更新会话标题、工作模式或 Agent Profile；同一事务追加 `SessionUpdated` 事件。
    fn update_session(
        &self,
        session_id: &str,
        update: SessionUpdate,
    ) -> RepoFuture<'_, Result<Session, StoreError>>;
    /// 归档或取消归档会话；同一事务追加 `SessionArchived` 事件。
    fn archive_session(
        &self,
        session_id: &str,
        archived: bool,
    ) -> RepoFuture<'_, Result<Session, StoreError>>;
    /// 软删除会话（隐藏会话但保留审计事件）；同一事务追加 `SessionDeleted` 事件。
    fn delete_session(&self, session_id: &str) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 返回归档会话标识列表；已软删除会话不计入。
    fn archived_session_ids(&self) -> RepoFuture<'_, Result<Vec<String>, StoreError>>;
}

/// 会话元数据更新请求（仅包含需要变更的字段）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionUpdate {
    /// 新标题。
    pub title: Option<String>,
    /// 新工作模式。
    pub mode: Option<String>,
    /// 新 Agent Profile；与 `clear_agent_profile` 互斥。
    pub agent_profile: Option<String>,
    /// 是否清空 Agent Profile。
    pub clear_agent_profile: bool,
    /// 新工作目录。
    pub cwd: Option<String>,
    /// 新的附加授权目录（替换语义）。
    pub additional_dirs: Option<Vec<String>>,
}

impl SessionUpdate {
    /// 是否包含任何变更项。
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.mode.is_none()
            && self.agent_profile.is_none()
            && !self.clear_agent_profile
            && self.cwd.is_none()
            && self.additional_dirs.is_none()
    }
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
    /// 按当前活动时间线祖先链读取会话消息（root → head）。
    fn list_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>>;
    /// 返回当前活动头消息 ID；空对话返回 `None`。
    fn active_head_message_id(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<String>, StoreError>>;
    /// 将活动时间线头切换到指定消息（或空对话）；目标必须存在于会话。
    fn set_active_head(
        &self,
        session_id: &str,
        head_message_id: Option<&str>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 返回指定消息的完整祖先链 ID（root → head）；缺父或成环返回数据损坏。
    fn ancestor_chain_ids(
        &self,
        session_id: &str,
        head_message_id: Option<&str>,
    ) -> RepoFuture<'_, Result<Vec<String>, StoreError>>;
    /// 判断 `ancestor_id` 是否位于 `descendant_id` 的祖先链上（含自身）。
    fn is_ancestor(
        &self,
        session_id: &str,
        ancestor_id: &str,
        descendant_id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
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
    /// 读取最近一次压缩（审计/诊断用途）。
    fn latest_compaction(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<Compaction>, StoreError>>;
    /// 读取当前活动头血统可见的最新压缩；回退后不返回被放弃分支的摘要。
    fn latest_for_head(
        &self,
        session_id: &str,
        active_head_message_id: Option<&str>,
    ) -> RepoFuture<'_, Result<Option<Compaction>, StoreError>>;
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
    /// 查询到期的待投递事件（未投递、未死信且 `available_at_ms <= now_ms`）。
    fn list_due(
        &self,
        now_ms: u64,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<OutboxEvent>, StoreError>>;
    /// 按主键读取事件状态。
    fn get(&self, id: i64) -> RepoFuture<'_, Result<Option<OutboxEvent>, StoreError>>;
    /// 标记事件已成功投递。
    fn mark_dispatched(&self, id: i64, now_ms: u64) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 记录一次失败并安排在 `available_at_ms` 之后重试。
    fn mark_retry(
        &self,
        id: i64,
        attempts: u32,
        available_at_ms: u64,
        error: &str,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 将事件标记为死信（达到最大尝试次数，不再自动投递）。
    fn mark_dead(
        &self,
        id: i64,
        attempts: u32,
        dead_at_ms: u64,
        error: &str,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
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
    /// 暂停指定会话拥有的活跃调度（`status=active` → `paused`，清空下一次触发时间）。
    fn pause_schedule(
        &self,
        session_id: &str,
        id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 恢复指定会话拥有的已暂停调度（`status=paused` → `active`，写入新的触发时间）。
    fn resume_schedule(
        &self,
        session_id: &str,
        id: &str,
        next_run_at_ms: u64,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 更新指定会话拥有的未完成调度定义（表达式/时区/提示词/周期/名称/下次触发）。
    fn update_schedule(
        &self,
        schedule: &CronSchedule,
        now_ms: u64,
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
