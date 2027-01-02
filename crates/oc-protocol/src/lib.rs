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
    RuntimeCostParams, RuntimeCostResult, RuntimeStatus, Session, SessionArchiveParams,
    SessionArchiveResult, SessionBtwParams, SessionBtwResult, SessionCompactParams,
    SessionCompactResult, SessionController, SessionCreateResult, SessionDeleteParams,
    SessionDeleteResult, SessionForkBoundary, SessionForkParams, SessionForkWorkspace, SessionGoal,
    SessionIdParams, SessionListResult, SessionMessagesResult, SessionShellCancelParams,
    SessionShellCancelResult, SessionShellParams, SessionShellResult, SessionShellStatus,
    SessionSummary, SessionSummaryResult, SessionUpdateParams, SessionUpdateResult,
    SkillDescriptor, SkillListParams, SkillListResult, SkillLoadParams, SkillLoadResult,
    TaskDeleteParams, TaskDeleteResult, TaskItemDto, TaskListParams, TaskListResult, TeamMemberDto,
    TeamRosterParams, TeamRosterResult, TerminalIdParams, TerminalKillResult, TerminalListParams,
    TerminalListResult, TerminalReadParams, TerminalReadResult, TerminalRemoveResult,
    TerminalResizeParams, TerminalResizeResult, TerminalSessionDto, TerminalSpawnParams,
    TerminalSpawnResult, TerminalWriteParams, TerminalWriteResult, TodoItem, TodoListResult,
    TodoStatus, ToolCall, ToolCallSpec, ToolStatus, ToolTicket, TransientEvent,
    TransientEventNotification, TurnCancelParams, TurnCancelResult, TurnResultStatus,
    TurnStartParams, TurnStartResult, TurnSubmitResult, WorkspaceFileMatch, WorkspaceGitDiffParams,
    WorkspaceGitDiffResult, WorkspaceRepositoryDiff, WorkspaceRepositoryDiffSkip,
    WorkspaceSearchParams, WorkspaceSearchResult, WorktreeDto, WorktreeListParams,
    WorktreeListResult, WorktreeRef,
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
pub mod constants;
pub use constants::{capabilities, config_keys, methods, modes, tools, workspace};
