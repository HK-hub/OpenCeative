//! Core 与客户端共享的协议类型和 JSON-RPC 信封。
//!
//! 本 crate 是依赖图的叶子：不得依赖存储、运行时、传输或 UI 层。
//! 这里的 Rust 定义是生成 JSON Schema 与后续客户端 SDK 类型的唯一事实源。

#![forbid(unsafe_code)]

mod jsonrpc;
mod schema;
mod types;

pub use jsonrpc::{
    JSON_RPC_VERSION, JsonRpcErrorCode, RequestId, RpcError, RpcNotification, RpcRequest,
    RpcResponse,
};
pub use schema::{ProtocolSchema, schema_bundle};
pub use types::{
    AgentListResult, AgentProfileDescriptor, AgentRunStep, ApprovalDecision, ApprovalListParams,
    ApprovalListResult, ApprovalRequest, ApprovalRespondParams, ApprovalRespondResult,
    ApprovalRisk, AskQuestionAnswer, AskQuestionItem, AskQuestionOption, AskUserQuestionResult,
    BackgroundKillParams, BackgroundKillResult, BackgroundListParams, BackgroundListResult,
    BackgroundOutputParams, BackgroundOutputResult, BackgroundTaskDto, CheckpointCreateParams,
    CheckpointCreateResult, CheckpointDeleteParams, CheckpointDeleteResult, CheckpointFileChange,
    CheckpointFileChangeKind, CheckpointKind, CheckpointListParams, CheckpointListResult,
    CheckpointPreview, CheckpointPreviewParams, CheckpointRestoreParams, CheckpointRestoreResult,
    CheckpointSummary, CheckpointWorkspaceStatus, ClientInfo, Compaction, ConfigDefinitionDto,
    ConfigGetParams, ConfigHistoryEntryDto, ConfigHistoryParams, ConfigHistoryResult,
    ConfigListParams, ConfigListResult, ConfigResolvedDto, ConfigSetParams, ConfigUnsetParams,
    ConfigUnsetResult, ConfigValueDto, ControllerClaimParams, ControllerClaimResult,
    ControllerMutationResult, ControllerReleaseParams, ControllerTransferParams,
    CreateSessionParams, CronControlParams, CronDeleteParams, CronDeleteResult, CronListParams,
    CronListResult, CronRunNowParams, CronRunNowResult, CronScheduleDto, CronScheduleResult,
    CronUpdateParams, CronUpdateResult, DEFAULT_CONFIG_ACTOR, Event, EventDesyncNotice, EventKind,
    EventNotification, EventSubscribeParams, EventSubscribeResult, EventTriggerCreateParams,
    EventTriggerCreateResult, EventTriggerDeleteParams, EventTriggerDeleteResult, EventTriggerDto,
    EventTriggerListParams, EventTriggerListResult, GoalControlParams, GoalGetParams, GoalResult,
    GoalSetParams, GoalStatus, HealthResult, InboxCancelParams, InboxCancelResult, InboxDelivery,
    InboxEditParams, InboxEditResult, InboxEnqueueParams, InboxEnqueueResult, InboxItem,
    InboxListParams, InboxListResult, InboxPause, InboxPriority, InboxReorderParams,
    InboxReorderResult, InboxResumeParams, InboxResumeResult, InboxSendNowParams,
    InboxSendNowResult, InboxStatus, InboxSteerParams, InboxSteerResult, InitializeParams,
    InitializeResult, ListEventsParams, ListEventsResult, McpElicitationActionDto,
    McpElicitationDto, McpElicitationListResult, McpElicitationRespondParams,
    McpElicitationRespondResult, MemoryDeleteParams, MemoryDeleteResult, MemoryEntryDto,
    MemoryListParams, MemoryListResult, MessageAttachment, MessageAttachmentKind, MessageNode,
    MessageReasoningBlock, MessageReasoningKind, MessageRole, ModeCapabilityPack, ModeListResult,
    ModelCapabilitiesDto, ModelCostSummaryDto, ModelDescriptorDto, ModelListParams,
    ModelListResult, PendingQuestion, PermissionExplainParams, PermissionExplainResult,
    PluginDescriptor, Project, ProjectAddParams, ProjectListResult, PromptListResult,
    PromptPreviewParams, PromptPreviewResult, PromptTemplateDescriptor, QuestionListParams,
    QuestionListResult, QuestionRespondParams, QuestionRespondResult, QuestionSelectionMode,
    RuntimeCostParams, RuntimeCostResult, RuntimeStatus, Session, SessionCompactParams,
    SessionCompactResult, SessionController, SessionCreateResult, SessionForkBoundary,
    SessionForkParams, SessionForkWorkspace, SessionGoal, SessionIdParams, SessionListResult,
    SessionMessagesResult, SessionSummary, SessionSummaryResult, SessionUpdateParams,
    SessionUpdateResult, SkillDescriptor, SkillListParams, SkillListResult, SkillLoadParams,
    SkillLoadResult, TaskDeleteParams, TaskDeleteResult, TaskItemDto, TaskListParams,
    TaskListResult, TerminalIdParams, TerminalKillResult, TerminalListParams, TerminalListResult,
    TerminalReadParams, TerminalReadResult, TerminalRemoveResult, TerminalResizeParams,
    TerminalResizeResult, TerminalSessionDto, TerminalSpawnParams, TerminalSpawnResult,
    TerminalWriteParams, TerminalWriteResult, TodoItem, TodoListResult, TodoStatus, ToolCall,
    ToolCallSpec, ToolStatus, ToolTicket, TransientEvent, TransientEventNotification,
    TurnCancelParams, TurnCancelResult, TurnResultStatus, TurnStartParams, TurnStartResult,
    TurnSubmitResult, WorkspaceFileMatch, WorkspaceSearchParams, WorkspaceSearchResult,
    WorktreeRef,
};

/// 在 `initialize` 握手阶段协商的协议版本标识。
///
/// 0.x 开发期尚未进行任何生产发布，版本固定为 `0.1.0`：破坏性协议变更直接
/// 更新 schema、生成物与全部调用方并删除旧实现，不递增本常量；首次正式发布
/// 并冻结协议后再按版本演进规则递增。
pub const PROTOCOL_VERSION: &str = "0.1.0";

/// 本地 IPC 单帧（换行分隔 JSON-RPC）最大字节数。
///
/// 服务端与客户端共用同一上限：接收到超长帧时按协议错误处理，并在解码阶段
/// 丢弃超限内容，避免恶意客户端用无换行长行耗尽内存。
pub const MAX_IPC_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// 会话工作模式稳定标识与校验。
pub mod modes {
    /// 编码模式。
    pub const CODE: &str = "code";
    /// 办公/写作模式。
    pub const WORK: &str = "work";
    /// 设计模式。
    pub const DESIGN: &str = "design";
    /// 团队协作模式。
    pub const TEAM: &str = "team";
    /// 未显式指定模式时的默认值。
    pub const DEFAULT: &str = CODE;
    /// 全部内置模式（顺序稳定）。
    pub const ALL: [&str; 4] = [CODE, WORK, DESIGN, TEAM];

    /// 判断模式标识是否为内置有效值。
    pub fn is_valid(mode: &str) -> bool {
        ALL.contains(&mode)
    }
}

/// 客户端可读写的配置中心键名（与 Core 配置常量保持一致，供客户端避免魔法字符串）。
pub mod config_keys {
    /// 默认模型 / 会话作用域模型覆盖键。
    pub const HARNESS_DEFAULT_MODEL: &str = "harness.default_model";
    /// 权限模式键（会话/项目/用户作用域）。
    pub const PERMISSION_MODE: &str = "permission.mode";
    /// 声明式权限规则数组键（会话/项目/用户作用域）。
    pub const PERMISSION_RULES: &str = "permission.rules";
}

/// Core 在握手时声明的能力标识，客户端与测试必须引用这些常量。
pub mod capabilities {
    /// 客户端可从事件游标继续读取会话事件。
    pub const EVENTS_CURSOR: &str = "events.cursor";
    /// 客户端可申请、释放或移交会话 controller 租约。
    pub const CONTROLLER_LEASE: &str = "controller.lease";
    /// 客户端可注册与查询本地项目。
    pub const PROJECT_MANAGE: &str = "project.manage";
    /// 客户端可创建与查询会话。
    pub const SESSION_MANAGE: &str = "session.manage";
    /// 客户端可以启动 Agent turn 并接收 turn 结果。
    pub const AGENT_TURN: &str = "agent.turn";
    /// 客户端可以响应工具审批请求。
    pub const TOOL_APPROVAL: &str = "tool.approval";
    /// 客户端可以接收并回答 `ask_user_question` 交互问题。
    pub const TOOL_QUESTION: &str = "tool.question";
    /// Core 支持将长会话压缩为追加式摘要事件。
    pub const CONTEXT_COMPACTION: &str = "context.compaction";
    /// 客户端可读写数据库配置中心。
    pub const CONFIG_MANAGE: &str = "config.manage";
    /// 客户端可查询持久化模型调用账单。
    pub const COST_LEDGER: &str = "cost.ledger";
    /// 客户端可读取并控制会话目标（Goal）。
    pub const GOAL_MANAGE: &str = "goal.manage";
    /// 客户端可查询工作区文件（用于 `@` 文件补全等只读能力）。
    pub const WORKSPACE_SEARCH: &str = "workspace.search_files";
    /// 客户端可管理持久终端会话。
    pub const TERMINAL_SESSIONS: &str = "terminal.sessions";
    /// 客户端可管理事件触发规则。
    pub const EVENT_TRIGGER_MANAGE: &str = "event_trigger.manage";
}

/// 内置工具名称，策略、注册表与插件必须引用同一组常量。
pub mod tools {
    /// 读取工作区文件。
    pub const READ_FILE: &str = "read_file";
    /// 创建或覆盖工作区文件。
    pub const WRITE_FILE: &str = "write_file";
    /// 按精确文本替换编辑文件。
    pub const EDIT_FILE: &str = "edit_file";
    /// 删除单个文件。
    pub const DELETE_FILE: &str = "delete_file";
    /// 移动或重命名文件。
    pub const MOVE_FILE: &str = "move_file";
    /// 列出目录内容。
    pub const LIST_DIR: &str = "list_dir";
    /// 按模式匹配路径。
    pub const GLOB: &str = "glob";
    /// 在工作区中检索文本。
    pub const GREP: &str = "grep";
    /// 启动本地进程执行命令。
    pub const RUN_COMMAND: &str = "run_command";
    /// 获取指定 URL 内容。
    pub const WEB_FETCH: &str = "web_fetch";
    /// 搜索公开网页。
    pub const WEB_SEARCH: &str = "web_search";
    /// 维护会话任务清单。
    pub const TODO_WRITE: &str = "todo_write";
    /// 写入或更新一条跨会话记忆。
    pub const REMEMBER: &str = "remember";
    /// 按标识删除一条记忆。
    pub const FORGET: &str = "forget";
    /// 搜索跨会话长期记忆。
    pub const MEMORY_SEARCH: &str = "memory_search";
    /// 按名称加载 Skill 完整指令（渐进式披露第二层）。
    pub const LOAD_SKILL: &str = "load_skill";
    /// 搜索并激活延迟工具（MCP/插件等）。
    pub const TOOL_SEARCH: &str = "tool_search";
    /// 搜索或列出模型可见技能（不返回正文）。
    pub const SKILL_SEARCH: &str = "skill_search";
    /// 向用户发起结构化问题并等待回答。
    pub const ASK_USER_QUESTION: &str = "ask_user_question";
    /// 读取当前会话目标状态。
    pub const GET_GOAL: &str = "get_goal";
    /// 在用户明确要求时创建会话目标。
    pub const CREATE_GOAL: &str = "create_goal";
    /// 更新目标状态（完成/阻塞/暂停）。
    pub const UPDATE_GOAL: &str = "update_goal";
    /// 按溢出引用分页读取被截断的完整工具输出。
    pub const READ_SPILL: &str = "read_spill";
    /// 创建一条会话任务（可带依赖）。
    pub const TASK_CREATE: &str = "task_create";
    /// 更新任务状态。
    pub const TASK_UPDATE: &str = "task_update";
    /// 列出会话任务。
    pub const TASK_LIST: &str = "task_list";
    /// 认领任务（指定任务或自动领取下一个可认领任务）。
    pub const TASK_CLAIM: &str = "task_claim";
    /// 删除一条任务（仍被其他任务依赖时拒绝）。
    pub const TASK_DELETE: &str = "task_delete";
    /// 创建任务级 Git worktree（可绑定 pending 任务）。
    pub const CREATE_WORKTREE: &str = "create_worktree";
    /// 移除任务级 Git worktree（默认拒绝脏工作区）。
    pub const REMOVE_WORKTREE: &str = "remove_worktree";
    /// 保留任务级 Git worktree（标记 kept）。
    pub const KEEP_WORKTREE: &str = "keep_worktree";
    /// 合并 worktree 分支到当前仓库分支。
    pub const MERGE_WORKTREE: &str = "merge_worktree";
    /// 为 worktree 分支创建 Pull Request。
    pub const CREATE_WORKTREE_PR: &str = "create_worktree_pr";
    /// 清理已无改动且未保留的 worktree。
    pub const CLEANUP_WORKTREES: &str = "cleanup_worktrees";
    /// 列出 MCP 服务器提供的资源（可按 server 过滤）。
    pub const LIST_MCP_RESOURCES: &str = "list_mcp_resources";
    /// 列出 MCP 服务器的资源 URI 模板（可按 server 过滤）。
    pub const LIST_MCP_RESOURCE_TEMPLATES: &str = "list_mcp_resource_templates";
    /// 按 URI 读取 MCP 资源内容。
    pub const READ_MCP_RESOURCE: &str = "read_mcp_resource";
    /// 列出 MCP 服务器提供的提示词模板（可按 server 过滤）。
    pub const LIST_MCP_PROMPTS: &str = "list_mcp_prompts";
    /// 获取 MCP 提示词渲染后的消息。
    pub const GET_MCP_PROMPT: &str = "get_mcp_prompt";
    /// 读取单条任务详情。
    pub const TASK_GET: &str = "task_get";
    /// 启动一个后台任务（长耗时命令）。
    pub const BACKGROUND_START: &str = "background_start";
    /// 列出当前会话的后台任务。
    pub const BACKGROUND_LIST: &str = "background_list";
    /// 读取后台任务输出的增量片段。
    pub const BACKGROUND_OUTPUT: &str = "background_output";
    /// 终止一个后台任务。
    pub const BACKGROUND_KILL: &str = "background_kill";
    /// 批量等待后台任务进入终态。
    pub const BACKGROUND_WAIT: &str = "background_wait";
    /// 委派一个独立上下文的子代理执行任务（可同步或后台）。
    pub const SUBAGENT: &str = "subagent";
    /// 列出当前会话创建的后台子代理及其状态。
    pub const SUBAGENT_LIST: &str = "subagent_list";
    /// 有界等待后台子代理结束并取回结果。
    pub const SUBAGENT_WAIT: &str = "subagent_wait";
    /// 终止一个运行中的后台子代理。
    pub const SUBAGENT_KILL: &str = "subagent_kill";
    /// 续聊一个已完成/空闲的子代理会话（复用其历史上下文）。
    pub const SUBAGENT_RESUME: &str = "subagent_resume";
    /// 创建一条定时提示词调度（cron 或一次性）。
    pub const CRON_CREATE: &str = "cron_create";
    /// 列出当前会话的定时任务。
    pub const CRON_LIST: &str = "cron_list";
    /// 删除当前会话的一条定时任务。
    pub const CRON_DELETE: &str = "cron_delete";
    /// 暂停当前会话的一条定时任务。
    pub const CRON_PAUSE: &str = "cron_pause";
    /// 恢复当前会话的一条已暂停定时任务。
    pub const CRON_RESUME: &str = "cron_resume";
    /// 更新当前会话的一条定时任务（表达式/提示词/时区/周期/名称）。
    pub const CRON_UPDATE: &str = "cron_update";
    /// 在当前 lead 会话下创建一个持久队友。
    pub const SPAWN_TEAMMATE: &str = "spawn_teammate";
    /// 向团队成员发送一条邮箱消息。
    pub const SEND_MESSAGE: &str = "send_message";
    /// 读取并消费当前会话的待处理邮箱消息。
    pub const CHECK_INBOX: &str = "check_inbox";
    /// 列出当前团队的 lead 与成员。
    pub const TEAM_LIST: &str = "team_list";
    /// lead 向指定 teammate 发起协作式关闭请求。
    pub const SHUTDOWN_TEAMMATE: &str = "shutdown_teammate";
    /// teammate 响应协作式关闭请求。
    pub const SHUTDOWN_RESPONSE: &str = "shutdown_response";
    /// teammate 提交计划并等待 lead 审批。
    pub const SUBMIT_PLAN: &str = "submit_plan";
    /// lead 批准或拒绝 teammate 提交的计划。
    pub const PLAN_APPROVAL_RESPONSE: &str = "plan_approval_response";
}

/// 协议暴露的稳定 JSON-RPC 方法名。
pub mod methods {
    /// 执行版本协商、认证与能力交换。
    pub const INITIALIZE: &str = "initialize";
    /// 返回本地运行时健康状态，不修改任何状态。
    pub const RUNTIME_HEALTH: &str = "runtime.health";
    /// 注册一个已存在的本地项目目录。
    pub const PROJECT_ADD: &str = "project.add";
    /// 列出已注册的项目。
    pub const PROJECT_LIST: &str = "project.list";
    /// 创建绑定项目与固定工作目录的会话。
    pub const SESSION_CREATE: &str = "session.create";
    /// 以现有顶层会话为源创建分叉会话（复制消息与待办）。
    pub const SESSION_FORK: &str = "session.fork";
    /// 更新会话元数据（标题、工作模式、Agent Profile）。
    pub const SESSION_UPDATE: &str = "session.update";
    /// 读取会话活动时间线的持久化消息历史。
    pub const SESSION_MESSAGES: &str = "session.messages";
    /// 按标识读取会话。
    pub const SESSION_GET: &str = "session.get";
    /// 列出全部本地会话。
    pub const SESSION_LIST: &str = "session.list";
    /// 读取由会话事件投影得到的会话摘要。
    pub const SESSION_SUMMARY: &str = "session.summary";
    /// 申请会话唯一的 active controller 租约。
    pub const SESSION_CONTROLLER_CLAIM: &str = "session.controller.claim";
    /// 释放调用方持有的 controller 租约。
    pub const SESSION_CONTROLLER_RELEASE: &str = "session.controller.release";
    /// 将 controller 租约移交给另一个客户端。
    pub const SESSION_CONTROLLER_TRANSFER: &str = "session.controller.transfer";
    /// 读取游标之后的会话事件。
    pub const EVENT_LIST: &str = "event.list";
    /// 建立带游标的实时事件订阅；后续事件通过 `event.notification` 推送。
    pub const EVENT_SUBSCRIBE: &str = "event.subscribe";
    /// 服务端推送的实时事件通知方法。
    pub const EVENT_NOTIFICATION: &str = "event.notification";
    /// 服务端推送的瞬时流式增量通知方法（不落库）。
    pub const EVENT_DELTA_NOTIFICATION: &str = "event.delta";
    /// 慢消费者失步时的重同步通知方法。
    pub const EVENT_DESYNC_NOTIFICATION: &str = "event.desync";
    /// 启动一轮 Agent 执行并等待完成。
    pub const TURN_START: &str = "turn.start";
    /// 异步提交一轮 Agent 执行并立即返回 turn 句柄。
    pub const TURN_SUBMIT: &str = "turn.submit";
    /// 取消指定会话中正在执行的 turn。
    pub const TURN_CANCEL: &str = "turn.cancel";
    /// 响应待处理工具审批请求。
    pub const APPROVAL_RESPOND: &str = "approval.respond";
    /// 列出当前待回答的用户问题组。
    pub const QUESTION_LIST: &str = "question.list";
    /// 提交用户问题组答案。
    pub const QUESTION_RESPOND: &str = "question.respond";
    /// 列出会话待处理审批请求。
    pub const APPROVAL_LIST: &str = "approval.list";
    /// 解释一次工具调用的权限决策。
    pub const PERMISSION_EXPLAIN: &str = "permission.explain";
    /// 手动压缩会话上下文。
    pub const SESSION_COMPACT: &str = "session.compact";
    /// 列出配置定义。
    pub const CONFIG_LIST: &str = "config.list";
    /// 按作用域解析单个配置有效值。
    pub const CONFIG_GET: &str = "config.get";
    /// 写入配置覆盖值。
    pub const CONFIG_SET: &str = "config.set";
    /// 删除配置覆盖值。
    pub const CONFIG_UNSET: &str = "config.unset";
    /// 查询配置变更历史。
    pub const CONFIG_HISTORY: &str = "config.history";
    /// 查询持久化模型调用成本汇总。
    pub const RUNTIME_COST: &str = "runtime.cost";
    /// 列出 Core 可用的工作模式能力包。
    pub const MODE_LIST: &str = "mode.list";
    /// 列出可选的 Agent Profile。
    pub const AGENT_LIST: &str = "agent.list";
    /// 读取会话当前待办清单。
    pub const TODO_LIST: &str = "todo.list";
    /// 读取会话当前目标。
    pub const GOAL_GET: &str = "goal.get";
    /// 创建或替换会话目标。
    pub const GOAL_SET: &str = "goal.set";
    /// 暂停会话目标。
    pub const GOAL_PAUSE: &str = "goal.pause";
    /// 恢复会话目标并开启新窗口。
    pub const GOAL_RESUME: &str = "goal.resume";
    /// 清除会话目标。
    pub const GOAL_CLEAR: &str = "goal.clear";
    /// 列出挂起中的 MCP Elicitation 请求。
    pub const MCP_ELICITATION_LIST: &str = "mcp.elicitation.list";
    /// 回答挂起中的 MCP Elicitation 请求。
    pub const MCP_ELICITATION_RESPOND: &str = "mcp.elicitation.respond";
    /// 向会话 Inbox 追加一条 pending 消息。
    pub const SESSION_INBOX_ENQUEUE: &str = "session.inbox.enqueue";
    /// 列出会话 Inbox 中的 pending 消息。
    pub const SESSION_INBOX_LIST: &str = "session.inbox.list";
    /// 编辑会话 Inbox 中的 pending 消息。
    pub const SESSION_INBOX_EDIT: &str = "session.inbox.edit";
    /// 取消会话 Inbox 中的 pending 消息。
    pub const SESSION_INBOX_CANCEL: &str = "session.inbox.cancel";
    /// 将 pending 消息切换为 steer 模式。
    pub const SESSION_INBOX_STEER: &str = "session.inbox.steer";
    /// 重排全部 pending 消息顺序。
    pub const SESSION_INBOX_REORDER: &str = "session.inbox.reorder";
    /// 立即发送 pending 消息（取消当前 turn 后优先投递）。
    pub const SESSION_INBOX_SEND_NOW: &str = "session.inbox.send_now";
    /// 清除 Inbox 暂停状态并唤醒自动推进。
    pub const SESSION_INBOX_RESUME: &str = "session.inbox.resume";
    /// 创建会话检查点（消息边界 + 待办/目标 + 可选工作区文件快照）。
    pub const SESSION_CHECKPOINT_CREATE: &str = "session.checkpoint.create";
    /// 列出会话检查点。
    pub const SESSION_CHECKPOINT_LIST: &str = "session.checkpoint.list";
    /// 预览恢复到检查点将影响的对话、待办与文件。
    pub const SESSION_CHECKPOINT_PREVIEW: &str = "session.checkpoint.preview";
    /// 恢复到指定检查点。
    pub const SESSION_CHECKPOINT_RESTORE: &str = "session.checkpoint.restore";
    /// 删除指定检查点。
    pub const SESSION_CHECKPOINT_DELETE: &str = "session.checkpoint.delete";
    /// 列出内置与自定义系统提示词模板。
    pub const PROMPT_LIST: &str = "prompt.list";
    /// 按模板与变量预览渲染后的系统提示词。
    pub const PROMPT_PREVIEW: &str = "prompt.preview";
    /// 列出长期记忆条目。
    pub const MEMORY_LIST: &str = "memory.list";
    /// 按标识删除长期记忆。
    pub const MEMORY_DELETE: &str = "memory.delete";
    /// 列出会话任务板（可过滤状态）。
    pub const TASK_LIST: &str = "task.list";
    /// 删除会话任务板任务（仍被依赖时拒绝）。
    pub const TASK_DELETE: &str = "task.delete";
    /// 列出可用技能（内置、用户与项目级）。
    pub const SKILL_LIST: &str = "skill.list";
    /// 加载技能正文与附带资源索引。
    pub const SKILL_LOAD: &str = "skill.load";
    /// 列出会话 Cron 定时任务。
    pub const CRON_LIST: &str = "cron.list";
    /// 删除 Cron 定时任务。
    pub const CRON_DELETE: &str = "cron.delete";
    /// 立即执行一次 Cron 任务。
    pub const CRON_RUN_NOW: &str = "cron.run_now";
    /// 暂停 Cron 定时任务。
    pub const CRON_PAUSE: &str = "cron.pause";
    /// 恢复已暂停的 Cron 定时任务。
    pub const CRON_RESUME: &str = "cron.resume";
    /// 更新 Cron 定时任务。
    pub const CRON_UPDATE: &str = "cron.update";
    /// 列出会话后台任务。
    pub const BACKGROUND_LIST: &str = "background.list";
    /// 读取后台任务输出。
    pub const BACKGROUND_OUTPUT: &str = "background.output";
    /// 终止后台任务。
    pub const BACKGROUND_KILL: &str = "background.kill";
    /// 列出可用模型目录（可触发远端刷新）。
    pub const MODEL_LIST: &str = "model.list";
    /// 列出持久终端会话。
    pub const TERMINAL_LIST: &str = "terminal.list";
    /// 启动持久终端会话。
    pub const TERMINAL_SPAWN: &str = "terminal.spawn";
    /// 向终端会话写入输入。
    pub const TERMINAL_WRITE: &str = "terminal.write";
    /// 读取终端输出增量。
    pub const TERMINAL_READ: &str = "terminal.read";
    /// 调整终端会话尺寸。
    pub const TERMINAL_RESIZE: &str = "terminal.resize";
    /// 终止终端会话进程。
    pub const TERMINAL_KILL: &str = "terminal.kill";
    /// 移除终端会话记录。
    pub const TERMINAL_REMOVE: &str = "terminal.remove";
    /// 搜索会话工作区文件（只读；用于客户端文件补全）。
    pub const WORKSPACE_SEARCH_FILES: &str = "workspace.search_files";
    /// 列出会话事件触发规则。
    pub const EVENT_TRIGGER_LIST: &str = "event_trigger.list";
    /// 创建会话事件触发规则。
    pub const EVENT_TRIGGER_CREATE: &str = "event_trigger.create";
    /// 删除会话事件触发规则。
    pub const EVENT_TRIGGER_DELETE: &str = "event_trigger.delete";
}
