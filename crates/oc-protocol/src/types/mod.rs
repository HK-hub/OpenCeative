//! 会话、控制器、事件、工具与 Agent 步骤的协议 DTO。
//!
//! 这些类型不包含运行时行为。除非字段名另有说明，
//! 时间戳统一表示 UTC Unix 毫秒。

mod agent;
mod catalog;
mod config;
mod cost;
mod event;
mod session;
mod session_summary;
mod system;
mod task;
mod todo;
mod tool;
mod turn;

pub use agent::{
    AgentListResult, AgentProfileDescriptor, AgentRunStep, MessageNode, MessageReasoningBlock,
    MessageReasoningKind, MessageRole, ModeCapabilityPack, ModeListResult, PluginDescriptor,
    ToolCallSpec,
};
pub use catalog::{
    MemoryDeleteParams, MemoryDeleteResult, MemoryEntryDto, MemoryListParams, MemoryListResult,
    PromptListResult, PromptPreviewParams, PromptPreviewResult, PromptTemplateDescriptor,
};
pub use config::{
    ConfigDefinitionDto, ConfigGetParams, ConfigHistoryEntryDto, ConfigHistoryParams,
    ConfigHistoryResult, ConfigListParams, ConfigListResult, ConfigResolvedDto, ConfigSetParams,
    ConfigUnsetParams, ConfigUnsetResult, ConfigValueDto, DEFAULT_CONFIG_ACTOR,
};
pub use cost::{ModelCostSummaryDto, RuntimeCostParams, RuntimeCostResult};
pub use event::{
    Event, EventDesyncNotice, EventKind, EventNotification, EventSubscribeParams,
    EventSubscribeResult, ListEventsParams, ListEventsResult,
};
pub use session::{
    ControllerClaimParams, ControllerClaimResult, ControllerMutationResult,
    ControllerReleaseParams, ControllerTransferParams, CreateSessionParams, Session,
    SessionController, SessionCreateResult, SessionIdParams, SessionListResult, WorktreeRef,
};
pub use session_summary::{SessionSummary, SessionSummaryResult};
pub use system::{
    ClientInfo, HealthResult, InitializeParams, InitializeResult, Project, ProjectAddParams,
    ProjectListResult, RuntimeStatus,
};
pub use task::{TaskDeleteParams, TaskDeleteResult, TaskItemDto, TaskListParams, TaskListResult};
pub use todo::{TodoItem, TodoListResult, TodoStatus};
pub use tool::{
    ApprovalDecision, ApprovalRequest, ApprovalRisk, Compaction, ToolCall, ToolStatus, ToolTicket,
};
pub use turn::{
    ApprovalRespondParams, ApprovalRespondResult, SessionCompactParams, SessionCompactResult,
    TurnCancelParams, TurnCancelResult, TurnResultStatus, TurnStartParams, TurnStartResult,
    TurnSubmitResult,
};
