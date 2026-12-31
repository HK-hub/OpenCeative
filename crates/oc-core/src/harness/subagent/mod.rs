//! 子代理体系：类型注册、同步/后台委派、子会话、完成通知与管理端口。
//!
//! 子代理以子会话运行（`Session::parent_session_id`/`delegation_depth`），
//! 复用 `ReActAgent`/`StateMachineAgentLoop` 与 `ScopedToolRegistry`；所有工具
//! 调用仍走父级同一 `PolicyEvaluator`/`ApprovalGateway`/`ExecutionEnvironment`。

mod child;
mod manager;
mod model;
mod notification;
mod ports;
mod profiles;
mod registry;
mod runtime;
mod settings;
mod state;
mod types;

#[cfg(test)]
pub(crate) use child::child_settings_provider;
#[cfg(test)]
pub(crate) use child::effective_allowed_tools;
pub use manager::DefaultSubagentManager;
pub use model::{ParentAwareSubagentModelResolver, SubagentModelResolver};
#[cfg(test)]
pub(crate) use notification::format_notification;
pub use ports::{SubagentFuture, SubagentManager};
pub use profiles::{PROFILE_EXPLORE, PROFILE_PLAN, builtin_profiles};
pub use registry::SubagentRegistry;
pub use runtime::SubagentRuntime;
pub use settings::{
    DEFAULT_SUBAGENT_MAX_CONCURRENT, DEFAULT_SUBAGENT_MAX_DEPTH, DEFAULT_SUBAGENT_MAX_MODEL_CALLS,
    DEFAULT_SUBAGENT_MAX_WAIT_MS, MAX_SUBAGENT_MAX_CONCURRENT, MAX_SUBAGENT_MAX_DEPTH,
    MAX_SUBAGENT_MAX_MODEL_CALLS, MAX_SUBAGENT_MAX_WAIT_MS, MIN_SUBAGENT_MAX_WAIT_MS,
    SubagentSettings,
};
pub use types::{
    DEFAULT_SUBAGENT_TYPE, MAX_RETAINED_SUBAGENTS_PER_PARENT, MAX_SUBAGENT_DESCRIPTION_CHARS,
    MAX_SUBAGENT_MODEL_CHARS, SUBAGENT_ISOLATION_NONE, SUBAGENT_ISOLATION_WORKTREE, SubagentError,
    SubagentIsolation, SubagentLaunch, SubagentOutcome, SubagentProfile, SubagentProfileInfo,
    SubagentRequest, SubagentResumeRequest, SubagentSnapshot, SubagentStatus, SubagentWorktree,
};
