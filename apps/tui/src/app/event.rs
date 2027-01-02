//! TUI 应用事件（AppEvent）定义；副作用见 `effect` / `effect_extra`。

use oc_client::{ClientEvent, ControllerStatus};
use oc_protocol::{
    AgentProfileDescriptor, ApprovalRequest, BackgroundTaskDto, CheckpointPreview,
    CheckpointRestoreResult, CheckpointSummary, ConfigDefinitionDto, CronScheduleDto,
    EventTriggerDto, HealthResult, InboxItem, InboxPause, MemoryEntryDto, MessageAttachment,
    ModeCapabilityPack, ModelDescriptorDto, PendingQuestion, Project, RuntimeCostResult, Session,
    SessionGoal, SessionSummary, SkillDescriptor, TaskItemDto, TerminalSessionDto, TodoItem,
    WorkspaceFileMatch, WorktreeDto,
};

pub use super::effect::Effect;
use super::modal::{ContextView, HookEntry};

/// 应用层输入事件。
pub enum AppEvent {
    /// 键盘事件。
    Key(crossterm::event::KeyEvent),
    /// 终端粘贴文本。
    Paste(String),
    /// 终端尺寸变化。
    Resize,
    /// 定时 tick。
    Tick,
    /// Core 连接就绪。
    CoreReady(oc_client::CoreClient),
    /// 连接失败。
    CoreFailed(String),
    /// 项目列表已加载。
    ProjectsLoaded(Vec<Project>),
    /// 会话列表已加载。
    SessionsLoaded {
        /// 未删除会话列表。
        sessions: Vec<Session>,
        /// 已归档会话标识。
        archived: Vec<String>,
    },
    /// 会话详情与历史快照已加载。
    SessionLoaded {
        /// 会话元数据。
        session: Session,
        /// 活动时间线消息。
        messages: Vec<oc_protocol::MessageNode>,
        /// 待审批列表。
        approvals: Vec<ApprovalRequest>,
        /// 待回答问题列表。
        questions: Vec<PendingQuestion>,
        /// 最后持久事件序号。
        last_seq: u64,
        /// 会话摘要（含 token 用量与最近模型）；读取失败时为 `None`。
        summary: Option<Box<SessionSummary>>,
    },
    /// 会话元数据已更新。
    SessionUpdated(Session),
    /// 会话归档状态已变更。
    SessionArchived {
        /// 目标会话。
        session_id: String,
        /// 是否已归档。
        archived: bool,
    },
    /// 会话已软删除。
    SessionDeleted(String),
    /// 会话作用域配置已加载（权限模式与默认模型）。
    SessionConfigLoaded {
        /// 权限模式。
        permission_mode: String,
        /// 默认模型标识。
        model: String,
    },
    /// 配置写入成功。
    ConfigApplied {
        /// 配置键。
        key: String,
        /// 生效值。
        value: serde_json::Value,
    },
    /// controller 申请结果。
    ControllerChecked {
        /// 目标会话。
        session_id: String,
        /// 结果。
        result: Result<ControllerStatus, String>,
    },
    /// controller 接管结果。
    ControllerTakenOver {
        /// 目标会话。
        session_id: String,
        /// 接管后的 epoch。
        lease_epoch: u64,
    },
    /// 事件流事件。
    ClientEvent(ClientEvent),
    /// 事件流连接错误。
    EventStreamError(String),
    /// 事件流重连成功。
    EventStreamReconnected,
    /// 审批列表已刷新。
    ApprovalsLoaded(Vec<ApprovalRequest>),
    /// 问题列表已刷新。
    QuestionsLoaded(Vec<PendingQuestion>),
    /// 模型目录已加载。
    ModelsLoaded(Vec<ModelDescriptorDto>),
    /// 模式列表已加载。
    ModesLoaded(Vec<ModeCapabilityPack>),
    /// Agent 列表已加载。
    AgentsLoaded(Vec<AgentProfileDescriptor>),
    /// 技能列表已加载。
    SkillsLoaded(Vec<SkillDescriptor>),
    /// 账单已加载。
    CostLoaded(RuntimeCostResult),
    /// 文件搜索结果。
    FilesSearched(Vec<WorkspaceFileMatch>),
    /// Inbox 队列已加载。
    InboxLoaded {
        /// pending 项。
        items: Vec<InboxItem>,
        /// 暂停状态。
        paused: Option<InboxPause>,
    },
    /// 检查点列表已加载。
    CheckpointsLoaded(Vec<CheckpointSummary>),
    /// 检查点预览已返回。
    CheckpointPreviewed(Box<CheckpointPreview>),
    /// 检查点恢复完成。
    CheckpointRestored(Box<CheckpointRestoreResult>),
    /// 会话分叉完成。
    SessionForked(Session),
    /// 会话面板数据已加载。
    PanelsLoaded {
        /// 待办。
        todos: Vec<TodoItem>,
        /// 任务板。
        tasks: Vec<TaskItemDto>,
        /// 目标。
        goal: Option<SessionGoal>,
        /// Cron。
        crons: Vec<CronScheduleDto>,
        /// 后台任务。
        background: Vec<BackgroundTaskDto>,
    },
    /// 会话目标已刷新（仅目标变化时使用，避免重复拉取其他面板数据）。
    GoalRefreshed(Option<SessionGoal>),
    /// 目录数据已加载（长期记忆与事件触发规则）。
    CatalogLoaded {
        /// 长期记忆条目。
        memories: Vec<MemoryEntryDto>,
        /// 会话事件触发规则。
        triggers: Vec<EventTriggerDto>,
    },
    /// 提示词模板已加载。
    PromptsLoaded(Vec<oc_protocol::PromptTemplateDescriptor>),
    /// MCP elicitation 列表已加载。
    McpElicitationsLoaded(Vec<oc_protocol::McpElicitationDto>),
    /// 目录详情已加载（技能正文、提示词装配结果或权限解释），以只读文本浮层展示。
    CatalogDetail {
        /// 标题文案键。
        title: crate::i18n::Text,
        /// 正文行。
        lines: Vec<String>,
    },
    /// 审批规则解释已返回（写回审批浮层）。
    ApprovalExplained {
        /// 审批请求标识。
        approval_id: String,
        /// 解释文本。
        explain: String,
    },
    /// 工作区 Git 差异已加载（`/diff`）。
    GitDiffLoaded(oc_protocol::WorkspaceGitDiffResult),
    /// 运行健康状态已加载（`/doctor`）。
    HealthLoaded(HealthResult),
    /// 用量与账单已加载（`/usage`、`/cost`）。
    UsageLoaded(RuntimeCostResult),
    /// 上下文统计已加载（`/context`）。
    ContextLoaded(ContextView),
    /// Hook 配置已加载（`/hooks`）。
    HooksLoaded(Vec<HookEntry>),
    /// 团队花名册已加载（`/team`）。
    TeamLoaded(Vec<oc_protocol::TeamMemberDto>),
    /// `/stop` 所需的本会话任务快照已加载。
    StopTasksReady {
        /// 目标会话。
        session_id: String,
        /// 运行中的后台任务标识。
        background_ids: Vec<String>,
        /// 运行中的终端标识。
        terminal_ids: Vec<String>,
    },
    /// 仓库 worktree 记录已加载（`/worktrees`）。
    WorktreesLoaded(Vec<WorktreeDto>),
    /// 回溯分叉完成（可选在打开新会话后继续回退文件）。
    BacktrackForked {
        /// 新会话。
        session: Session,
        /// 是否在打开新会话后继续打开检查点面板。
        restore_files: bool,
    },
    /// 权限规则已加载。
    PermissionRulesLoaded(Vec<serde_json::Value>),
    /// 配置定义已加载。
    ConfigDefinitionsLoaded(Vec<ConfigDefinitionDto>),
    /// 配置有效值已加载（用于编辑预填）。
    ConfigValueLoaded {
        /// 配置键。
        key: String,
        /// 当前有效值。
        value: serde_json::Value,
    },
    /// 终端会话列表已加载。
    TerminalsLoaded(Vec<TerminalSessionDto>),
    /// 终端会话已启动。
    TerminalSpawned(TerminalSessionDto),
    /// 终端增量输出。
    TerminalOutput {
        /// 终端标识。
        terminal_id: String,
        /// base64 编码输出。
        data_base64: String,
        /// 下一次读取游标。
        next_cursor: u64,
        /// 会话状态。
        status: String,
        /// 退出码。
        exit_code: Option<i32>,
    },
    /// 终端尺寸已调整。
    TerminalResized(TerminalSessionDto),
    /// 终端已终止或移除。
    TerminalClosed(String),
    /// 用户 Shell 命令已结束。
    ShellFinished(oc_protocol::SessionShellResult),
    /// 用户 Shell RPC 失败。
    ShellFailed {
        /// Shell 标识。
        shell_id: String,
        /// 错误信息。
        message: String,
    },
    /// 用户 Shell 取消请求已处理。
    ShellCancelAck {
        /// Shell 标识。
        shell_id: String,
        /// 是否找到运行中的 Shell 并发送取消信号。
        cancel_requested: bool,
    },
    /// 侧问请求已返回（成功或失败）。
    SideQuestionLoaded {
        /// 对应的问题。
        question: String,
        /// 回答或错误文本。
        answer: Result<String, String>,
    },
    /// 后台任务输出已读取。
    BackgroundOutputLoaded {
        /// 任务标识。
        task_id: String,
        /// 输出文本。
        content: String,
        /// 下次偏移。
        next_offset: u64,
        /// 是否丢失前缀。
        lost_prefix: bool,
    },
    /// 附件已读取并加入输入框。
    AttachmentLoaded(MessageAttachment),
    /// 通用 RPC 失败。
    RpcFailed {
        /// 失败操作上下文文案键。
        context: crate::i18n::Text,
        /// 错误信息。
        message: String,
    },
    /// 轻量提示。
    Notice(crate::i18n::LocalizedText),
}
