//! Agent Loop 状态机驱动：`StateMachineAgentLoop` 与 Turn 协调。
//!
//! 所有依赖均通过端口注入：会话/消息/事件/快照仓储、Provider、
//! ContextAssembler、CompactionEngine、ToolExecutor、时钟、ID 与遥测。
//! 本模块只编排 `AgentRun` 状态机、持久化快照与事件，不直接访问 SQL、
//! HTTP 或文件系统。

mod assembly;
mod context_step;
mod error;
mod factory;
mod hook_events;
mod loop_runner;
mod memory_extract;
mod model_step;
mod model_stream;
mod outer_policy;
mod pipeline;
mod ports;
mod prompt_input;
mod recall;
mod recovery;
mod recovery_step;
mod runtime;
mod state_machine;
mod step;
mod stop_hooks;
mod support;
mod tool_recovery;
mod tool_step;
mod transient;
mod turn_lifecycle;
mod turn_registry;
mod types;

pub use assembly::AgentLoopDeps;
pub use error::TurnError;
pub use factory::{AgentLoopFactory, AgentLoopFactoryDeps};
pub use outer_policy::{OuterPolicyBus, SessionTurnPermit, WakeSource};
pub use ports::{AgentLoop, TurnCoordinator};
pub use runtime::{LoopRuntime, LoopRuntimeDeps};
pub use state_machine::StateMachineAgentLoop;
pub use transient::{
    SharedTransientEventBus, TRANSIENT_CHANNEL_CAPACITY, TransientEventBus, TransientEventSink,
};
pub use turn_registry::{SessionExclusiveGuard, TurnGuard, TurnRegistry};
pub use types::{
    AgentLoopFuture, CrashRecoveryAction, LoopRequest, RecoveredRun, RecoveryReport,
    TurnIdentifiers, TurnMeta,
};
