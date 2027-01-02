//! 会话、控制器、事件、工具与 Agent 步骤的协议 DTO。
//!
//! 这些类型不包含运行时行为。除非字段名另有说明，
//! 时间戳统一表示 UTC Unix 毫秒。

mod agent;
mod background;
mod catalog;
mod checkpoint;
mod config;
mod cost;
mod cron;
mod event;
mod event_trigger;
mod goal;
mod inbox;
mod mcp;
mod model;
mod question;
mod session;
mod session_summary;
mod shell;
mod side_question;
mod system;
mod task;
mod team;
mod terminal;
mod todo;
mod tool;
mod turn;
mod workspace;
mod worktree;

pub use agent::{
    AgentListResult, AgentProfileDescriptor, AgentRunStep, MessageAttachment,
    MessageAttachmentKind, MessageNode, MessageReasoningBlock, MessageReasoningKind, MessageRole,
    ModeCapabilityPack, ModeListResult, PluginDescriptor, ToolCallSpec,
};
pub use background::{
    BackgroundKillParams, BackgroundKillResult, BackgroundListParams, BackgroundListResult,
    BackgroundOutputParams, BackgroundOutputResult, BackgroundTaskDto,
};
pub use catalog::{
    MemoryDeleteParams, MemoryDeleteResult, MemoryEntryDto, MemoryListParams, MemoryListResult,
    PromptListResult, PromptPreviewParams, PromptPreviewResult, PromptTemplateDescriptor,
    SkillDescriptor, SkillListParams, SkillListResult, SkillLoadParams, SkillLoadResult,
};
pub use checkpoint::{
    CheckpointCreateParams, CheckpointCreateResult, CheckpointDeleteParams, CheckpointDeleteResult,
    CheckpointFileChange, CheckpointFileChangeKind, CheckpointKind, CheckpointListParams,
    CheckpointListResult, CheckpointPreview, CheckpointPreviewParams, CheckpointRestoreParams,
    CheckpointRestoreResult, CheckpointSummary, CheckpointWorkspaceStatus,
};
pub use config::{
    ConfigDefinitionDto, ConfigGetParams, ConfigHistoryEntryDto, ConfigHistoryParams,
    ConfigHistoryResult, ConfigListParams, ConfigListResult, ConfigResolvedDto, ConfigSetParams,
    ConfigUnsetParams, ConfigUnsetResult, ConfigValueDto, DEFAULT_CONFIG_ACTOR,
};
pub use cost::{ModelCostSummaryDto, RuntimeCostParams, RuntimeCostResult};
pub use cron::{
    CronControlParams, CronDeleteParams, CronDeleteResult, CronListParams, CronListResult,
    CronRunNowParams, CronRunNowResult, CronScheduleDto, CronScheduleResult, CronUpdateParams,
    CronUpdateResult,
};
pub use event::{
    Event, EventDesyncNotice, EventKind, EventNotification, EventSubscribeParams,
    EventSubscribeResult, ListEventsParams, ListEventsResult, TransientEvent,
    TransientEventNotification,
};
pub use event_trigger::{
    EventTriggerCreateParams, EventTriggerCreateResult, EventTriggerDeleteParams,
    EventTriggerDeleteResult, EventTriggerDto, EventTriggerListParams, EventTriggerListResult,
};
pub use goal::{
    GoalControlParams, GoalGetParams, GoalResult, GoalSetParams, GoalStatus, SessionGoal,
};
pub use inbox::{
    InboxCancelParams, InboxCancelResult, InboxDelivery, InboxEditParams, InboxEditResult,
    InboxEnqueueParams, InboxEnqueueResult, InboxItem, InboxListParams, InboxListResult,
    InboxPause, InboxPriority, InboxReorderParams, InboxReorderResult, InboxResumeParams,
    InboxResumeResult, InboxSendNowParams, InboxSendNowResult, InboxStatus, InboxSteerParams,
    InboxSteerResult,
};
pub use mcp::{
    McpElicitationActionDto, McpElicitationDto, McpElicitationListResult,
    McpElicitationRespondParams, McpElicitationRespondResult,
};
pub use model::{ModelCapabilitiesDto, ModelDescriptorDto, ModelListParams, ModelListResult};
pub use question::{
    AskQuestionAnswer, AskQuestionItem, AskQuestionOption, AskUserQuestionResult, PendingQuestion,
    QuestionListParams, QuestionListResult, QuestionRespondParams, QuestionRespondResult,
    QuestionSelectionMode,
};
pub use session::{
    ControllerClaimParams, ControllerClaimResult, ControllerMutationResult,
    ControllerReleaseParams, ControllerTransferParams, CreateSessionParams, Session,
    SessionArchiveParams, SessionArchiveResult, SessionController, SessionCreateResult,
    SessionDeleteParams, SessionDeleteResult, SessionForkBoundary, SessionForkParams,
    SessionForkWorkspace, SessionIdParams, SessionListResult, SessionMessagesResult,
    SessionUpdateParams, SessionUpdateResult, WorktreeRef,
};
pub use session_summary::{SessionSummary, SessionSummaryResult};
pub use shell::{
    SessionShellCancelParams, SessionShellCancelResult, SessionShellParams, SessionShellResult,
    SessionShellStatus,
};
pub use side_question::{SessionBtwParams, SessionBtwResult};
pub use system::{
    ClientInfo, HealthResult, InitializeParams, InitializeResult, Project, ProjectAddParams,
    ProjectListResult, RuntimeStatus,
};
pub use task::{TaskDeleteParams, TaskDeleteResult, TaskItemDto, TaskListParams, TaskListResult};
pub use team::{TeamMemberDto, TeamRosterParams, TeamRosterResult};
pub use terminal::{
    TerminalIdParams, TerminalKillResult, TerminalListParams, TerminalListResult,
    TerminalReadParams, TerminalReadResult, TerminalRemoveResult, TerminalResizeParams,
    TerminalResizeResult, TerminalSessionDto, TerminalSpawnParams, TerminalSpawnResult,
    TerminalWriteParams, TerminalWriteResult,
};
pub use todo::{TodoItem, TodoListResult, TodoStatus};
pub use tool::{
    ApprovalDecision, ApprovalListParams, ApprovalListResult, ApprovalRequest, ApprovalRisk,
    Compaction, PermissionExplainParams, PermissionExplainResult, ToolCall, ToolStatus, ToolTicket,
};
pub use turn::{
    ApprovalRespondParams, ApprovalRespondResult, SessionCompactParams, SessionCompactResult,
    TurnCancelParams, TurnCancelResult, TurnResultStatus, TurnStartParams, TurnStartResult,
    TurnSubmitResult,
};
pub use workspace::{
    WorkspaceFileMatch, WorkspaceGitDiffParams, WorkspaceGitDiffResult, WorkspaceRepositoryDiff,
    WorkspaceRepositoryDiffSkip, WorkspaceSearchParams, WorkspaceSearchResult,
};
pub use worktree::{WorktreeDto, WorktreeListParams, WorktreeListResult};
