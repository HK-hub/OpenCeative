//! 用于生成版本化 JSON Schema 产物的根聚合定义。

use schemars::{JsonSchema, schema_for};
use serde_json::Value;

use crate::{
    AgentListResult, AgentProfileDescriptor, AgentRunStep, ApprovalRequest, ApprovalRespondParams,
    ApprovalRespondResult, Compaction, ConfigDefinitionDto, ConfigGetParams, ConfigHistoryEntryDto,
    ConfigHistoryParams, ConfigHistoryResult, ConfigListParams, ConfigListResult,
    ConfigResolvedDto, ConfigSetParams, ConfigUnsetParams, ConfigUnsetResult, ConfigValueDto,
    ControllerClaimParams, ControllerClaimResult, ControllerMutationResult,
    ControllerReleaseParams, ControllerTransferParams, CreateSessionParams, CronControlParams,
    CronDeleteParams, CronDeleteResult, CronListParams, CronListResult, CronRunNowParams,
    CronRunNowResult, CronScheduleDto, CronScheduleResult, Event, EventDesyncNotice,
    EventNotification, EventSubscribeParams, EventSubscribeResult, GoalControlParams,
    GoalGetParams, GoalResult, GoalSetParams, GoalStatus, HealthResult, InitializeParams,
    InitializeResult, ListEventsParams, ListEventsResult, MemoryDeleteParams, MemoryDeleteResult,
    MemoryEntryDto, MemoryListParams, MemoryListResult, MessageNode, ModeCapabilityPack,
    ModeListResult, ModelCostSummaryDto, PluginDescriptor, Project, ProjectAddParams,
    ProjectListResult, PromptListResult, PromptPreviewParams, PromptPreviewResult,
    PromptTemplateDescriptor, RpcNotification, RpcRequest, RpcResponse, RuntimeCostParams,
    RuntimeCostResult, Session, SessionArchiveParams, SessionArchiveResult, SessionBtwParams,
    SessionBtwResult, SessionCompactParams, SessionCompactResult, SessionCreateResult,
    SessionDeleteParams, SessionDeleteResult, SessionForkParams, SessionGoal, SessionIdParams,
    SessionListResult, SessionShellCancelParams, SessionShellCancelResult, SessionShellParams,
    SessionShellResult, SessionSummary, SessionSummaryResult, TaskDeleteParams, TaskDeleteResult,
    TaskItemDto, TaskListParams, TaskListResult, TeamMemberDto, TeamRosterParams, TeamRosterResult,
    TodoItem, TodoListResult, TodoStatus, ToolCall, ToolTicket, TurnCancelParams, TurnCancelResult,
    TurnStartParams, TurnStartResult, TurnSubmitResult, WorkspaceFileMatch, WorkspaceGitDiffParams,
    WorkspaceGitDiffResult, WorkspaceRepositoryDiff, WorkspaceRepositoryDiffSkip,
    WorkspaceSearchParams, WorkspaceSearchResult,
};

/// 包含全部公开协议 DTO 的聚合 Schema 根。
///
/// 只生成一个聚合根可以保持 JSON Schema 输出确定，
/// 并让客户端从单一产物生成 TypeScript 类型。
#[derive(JsonSchema)]
pub struct ProtocolSchema {
    /// JSON-RPC 请求信封。
    pub rpc_request: RpcRequest,
    /// JSON-RPC 通知信封。
    pub rpc_notification: RpcNotification,
    /// JSON-RPC 响应信封。
    pub rpc_response: RpcResponse,
    /// `initialize` 请求参数。
    pub initialize_params: InitializeParams,
    /// `initialize` 返回结果。
    pub initialize_result: InitializeResult,
    /// `runtime.health` 返回结果。
    pub health_result: HealthResult,
    /// `project.add` 请求参数。
    pub project_add_params: ProjectAddParams,
    /// 已注册的本地项目。
    pub project: Project,
    /// `project.list` 返回结果。
    pub project_list_result: ProjectListResult,
    /// `session.create` 请求参数。
    pub create_session_params: CreateSessionParams,
    /// Core 持久化的会话状态。
    pub session: Session,
    /// `session.create` 返回结果。
    pub session_create_result: SessionCreateResult,
    /// `session.fork` 请求参数。
    pub session_fork_params: SessionForkParams,
    /// 只引用会话标识的请求参数。
    pub session_id_params: SessionIdParams,
    /// `session.list` 返回结果。
    pub session_list_result: SessionListResult,
    /// `session.archive` 请求参数。
    pub session_archive_params: SessionArchiveParams,
    /// `session.archive` 返回结果。
    pub session_archive_result: SessionArchiveResult,
    /// `session.delete` 请求参数。
    pub session_delete_params: SessionDeleteParams,
    /// `session.delete` 返回结果。
    pub session_delete_result: SessionDeleteResult,
    /// 由会话事件投影得到的会话摘要。
    pub session_summary: SessionSummary,
    /// `session.summary` 返回结果。
    pub session_summary_result: SessionSummaryResult,
    /// 申请 controller 租约的参数。
    pub controller_claim_params: ControllerClaimParams,
    /// 申请 controller 租约的结果。
    pub controller_claim_result: ControllerClaimResult,
    /// 释放 controller 租约的参数。
    pub controller_release_params: ControllerReleaseParams,
    /// 移交 controller 租约的参数。
    pub controller_transfer_params: ControllerTransferParams,
    /// 释放或移交 controller 租约的结果。
    pub controller_mutation_result: ControllerMutationResult,
    /// 只追加的会话事件。
    pub event: Event,
    /// `event.list` 请求参数。
    pub list_events_params: ListEventsParams,
    /// `event.list` 返回结果。
    pub list_events_result: ListEventsResult,
    /// `event.subscribe` 请求参数。
    pub event_subscribe_params: EventSubscribeParams,
    /// `event.subscribe` 返回结果。
    pub event_subscribe_result: EventSubscribeResult,
    /// 实时事件通知载荷。
    pub event_notification: EventNotification,
    /// 慢消费者重同步通知载荷。
    pub event_desync_notice: EventDesyncNotice,
    /// 已记录的工具调用。
    pub tool_call: ToolCall,
    /// 待处理或已处理的审批请求。
    pub approval_request: ApprovalRequest,
    /// 上下文压缩记录。
    pub compaction: Compaction,
    /// 单次使用的工具执行 ticket。
    pub tool_ticket: ToolTicket,
    /// 纯 AgentRun 状态机输出的下一步动作。
    pub agent_run_step: AgentRunStep,
    /// 插件注册的模式能力包声明。
    pub mode_capability_pack: ModeCapabilityPack,
    /// `mode.list` 返回结果。
    pub mode_list_result: ModeListResult,
    /// 可选择的 Agent Profile 描述。
    pub agent_profile_descriptor: AgentProfileDescriptor,
    /// `agent.list` 返回结果。
    pub agent_list_result: AgentListResult,
    /// 插件身份与版本元数据。
    pub plugin_descriptor: PluginDescriptor,
    /// 会话消息节点。
    pub message_node: MessageNode,
    /// `turn.start` 请求参数。
    pub turn_start_params: TurnStartParams,
    /// `turn.start` 返回结果。
    pub turn_start_result: TurnStartResult,
    /// `turn.submit` 返回的异步句柄。
    pub turn_submit_result: TurnSubmitResult,
    /// `turn.cancel` 请求参数。
    pub turn_cancel_params: TurnCancelParams,
    /// `turn.cancel` 返回结果。
    pub turn_cancel_result: TurnCancelResult,
    /// `approval.respond` 请求参数。
    pub approval_respond_params: ApprovalRespondParams,
    /// `approval.respond` 返回结果。
    pub approval_respond_result: ApprovalRespondResult,
    /// `session.compact` 请求参数。
    pub session_compact_params: SessionCompactParams,
    /// `session.compact` 返回结果。
    pub session_compact_result: SessionCompactResult,
    /// `session.shell` 请求参数。
    pub session_shell_params: SessionShellParams,
    /// `session.shell` 返回结果。
    pub session_shell_result: SessionShellResult,
    /// `session.shell.cancel` 请求参数。
    pub session_shell_cancel_params: SessionShellCancelParams,
    /// `session.shell.cancel` 返回结果。
    pub session_shell_cancel_result: SessionShellCancelResult,
    /// `session.btw` 请求参数。
    pub session_btw_params: SessionBtwParams,
    /// `session.btw` 返回结果。
    pub session_btw_result: SessionBtwResult,
    /// Cron 调度快照。
    pub cron_schedule: CronScheduleDto,
    /// `cron.list` 请求参数。
    pub cron_list_params: CronListParams,
    /// `cron.list` 返回结果。
    pub cron_list_result: CronListResult,
    /// `cron.delete` 请求参数。
    pub cron_delete_params: CronDeleteParams,
    /// `cron.delete` 返回结果。
    pub cron_delete_result: CronDeleteResult,
    /// `cron.run_now` 请求参数。
    pub cron_run_now_params: CronRunNowParams,
    /// `cron.run_now` 返回结果。
    pub cron_run_now_result: CronRunNowResult,
    /// `cron.pause` / `cron.resume` 请求参数。
    pub cron_control_params: CronControlParams,
    /// `cron.pause` / `cron.resume` 返回结果。
    pub cron_schedule_result: CronScheduleResult,
    /// 待办事项状态。
    pub todo_status: TodoStatus,
    /// 一条会话待办事项。
    pub todo_item: TodoItem,
    /// `todo.list` 返回结果。
    pub todo_list_result: TodoListResult,
    /// 目标状态。
    pub goal_status: GoalStatus,
    /// 会话级目标记录。
    pub session_goal: SessionGoal,
    /// `goal.get` 请求参数。
    pub goal_get_params: GoalGetParams,
    /// `goal.set` 请求参数。
    pub goal_set_params: GoalSetParams,
    /// `goal.pause` / `goal.resume` / `goal.clear` 请求参数。
    pub goal_control_params: GoalControlParams,
    /// 全部 `goal.*` RPC 的统一返回结果。
    pub goal_result: GoalResult,
    /// 系统提示词模板描述。
    pub prompt_template_descriptor: PromptTemplateDescriptor,
    /// `prompt.list` 返回结果。
    pub prompt_list_result: PromptListResult,
    /// `prompt.preview` 请求参数。
    pub prompt_preview_params: PromptPreviewParams,
    /// `prompt.preview` 返回结果。
    pub prompt_preview_result: PromptPreviewResult,
    /// 记忆条目 DTO。
    pub memory_entry: MemoryEntryDto,
    /// `memory.list` 请求参数。
    pub memory_list_params: MemoryListParams,
    /// `memory.list` 返回结果。
    pub memory_list_result: MemoryListResult,
    /// `memory.delete` 请求参数。
    pub memory_delete_params: MemoryDeleteParams,
    /// `memory.delete` 返回结果。
    pub memory_delete_result: MemoryDeleteResult,
    /// 任务条目 DTO。
    pub task_item: TaskItemDto,
    /// `task.list` 请求参数。
    pub task_list_params: TaskListParams,
    /// `task.list` 返回结果。
    pub task_list_result: TaskListResult,
    /// `task.delete` 请求参数。
    pub task_delete_params: TaskDeleteParams,
    /// `task.delete` 返回结果。
    pub task_delete_result: TaskDeleteResult,
    /// `config.list` 请求参数。
    pub config_list_params: ConfigListParams,
    /// 配置定义 DTO。
    pub config_definition: ConfigDefinitionDto,
    /// `config.list` 返回结果。
    pub config_list_result: ConfigListResult,
    /// `config.get` 请求参数。
    pub config_get_params: ConfigGetParams,
    /// 解析后的有效配置。
    pub config_resolved: ConfigResolvedDto,
    /// `config.set` 请求参数。
    pub config_set_params: ConfigSetParams,
    /// 配置覆盖值 DTO。
    pub config_value: ConfigValueDto,
    /// `config.unset` 请求参数。
    pub config_unset_params: ConfigUnsetParams,
    /// `config.unset` 返回结果。
    pub config_unset_result: ConfigUnsetResult,
    /// `config.history` 请求参数。
    pub config_history_params: ConfigHistoryParams,
    /// 配置历史记录 DTO。
    pub config_history_entry: ConfigHistoryEntryDto,
    /// `config.history` 返回结果。
    pub config_history_result: ConfigHistoryResult,
    /// `runtime.cost` 请求参数。
    pub runtime_cost_params: RuntimeCostParams,
    /// 单个模型成本汇总。
    pub model_cost_summary: ModelCostSummaryDto,
    /// `runtime.cost` 返回结果。
    pub runtime_cost_result: RuntimeCostResult,
    /// `team.roster` 请求参数。
    pub team_roster_params: TeamRosterParams,
    /// 团队成员快照。
    pub team_member: TeamMemberDto,
    /// `team.roster` 返回结果。
    pub team_roster_result: TeamRosterResult,
    /// `workspace.search_files` 请求参数。
    pub workspace_search_params: WorkspaceSearchParams,
    /// 工作区文件匹配项。
    pub workspace_file_match: WorkspaceFileMatch,
    /// `workspace.search_files` 返回结果。
    pub workspace_search_result: WorkspaceSearchResult,
    /// `workspace.git_diff` 请求参数。
    pub workspace_git_diff_params: WorkspaceGitDiffParams,
    /// 单个仓库的 Git 差异快照。
    pub workspace_repository_diff: WorkspaceRepositoryDiff,
    /// 被跳过的授权目录。
    pub workspace_repository_diff_skip: WorkspaceRepositoryDiffSkip,
    /// `workspace.git_diff` 返回结果。
    pub workspace_git_diff_result: WorkspaceGitDiffResult,
}

/// 生成聚合后的协议 JSON Schema。
pub fn schema_bundle() -> Result<Value, serde_json::Error> {
    serde_json::to_value(schema_for!(ProtocolSchema))
}
