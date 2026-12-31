//! Hook 体系：覆盖会话、环境、提示词/上下文、模型、工具、权限、压缩、
//! turn 终止与子代理生命周期的可插拔事件总线。
//!
//! - [`EventListener`] 是统一监听器端口，提供同步（[`SyncEventListener`]）与
//!   异步（[`AsyncEventListener`]）适配器，以及阻塞（`Blocking`）与后台
//!   （`Background`）两种执行模式；
//! - [`HookRegistry`] 并发执行阻塞监听器并按注册顺序确定性聚合结果，后台监听器
//!   在 Tokio 任务中执行、不阻塞主流程；
//! - 与策略/审批的分工：策略决定 allow/ask/deny，审批负责人工确认，Hook 提供
//!   旁路观察、附加上下文与可编程阻断/允许/输入输出改写。

mod background;
mod command;
mod context;
mod event;
mod listener;
mod outcome;
mod payload;
mod recording;
mod registry;
mod scope;
mod settings;

pub use command::CommandHookRunner;
pub use context::HookContext;
pub use event::HookEvent;
pub use listener::{
    AsyncEventListener, EventListener, HookFuture, ListenerMode, SyncEventListener,
};
pub use outcome::{HookOutcome, HookVerdict, NamedHookOutcome, merge_outcomes};
pub use payload::{
    CompactPayload, ConfigChangePayload, ContextPayload, CwdPayload, EnvironmentPayload,
    FileChangedPayload, HookPayload, InstructionsPayload, ModelPayload, ModelSwitchPayload,
    NotificationPayload, PermissionPayload, PromptPayload, SessionPayload, StepPayload,
    StopOutcome, StopPayload, SubagentPayload, TaskPayload, ToolBatchItemPayload, ToolBatchPayload,
    ToolPayload, TurnPayload, UserPromptPayload, WorktreePayload,
};
pub use recording::RecordingHook;
pub use registry::{AuditHook, HOOK_SESSION_END_REASON_SHUTDOWN, HookRegistry};
pub use scope::HookScope;
pub use settings::{
    DEFAULT_HOOK_LISTENER_TIMEOUT_MS, DEFAULT_HOOK_MAX_BACKGROUND_TASKS,
    DEFAULT_HOOK_MAX_CONTEXT_CHARS, DEFAULT_HOOK_MAX_OUTPUT_BYTES,
    DEFAULT_HOOK_REQUEST_FINISH_MAX_RETRIES, DEFAULT_HOOK_STOP_FEEDBACK_MAX_CHARS,
    DEFAULT_HOOK_TIMEOUT_MS, HookCommandConfig, HookExecutionMode, HookFailureMode, HooksSettings,
    MAX_HOOK_ARG_CHARS, MAX_HOOK_ARGV_ITEMS, MAX_HOOK_COMMANDS, MAX_HOOK_ID_CHARS,
    MAX_HOOK_LISTENER_TIMEOUT_MS, MAX_HOOK_MAX_BACKGROUND_TASKS, MAX_HOOK_MAX_CONTEXT_CHARS,
    MAX_HOOK_MAX_OUTPUT_BYTES, MAX_HOOK_REQUEST_FINISH_MAX_RETRIES,
    MAX_HOOK_STOP_FEEDBACK_MAX_CHARS, MAX_HOOK_TIMEOUT_MS,
};
