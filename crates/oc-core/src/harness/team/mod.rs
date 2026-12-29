//! Agent Teams（s15）：持久化成员/邮箱、多轮 teammate worker 与共享任务板。
//!
//! 团队以 lead 会话为根；teammate 是挂载在 lead 之下的独立会话，拥有自己的
//! 上下文与工具白名单。消息先写入 SQLite 邮箱，lead 空闲时自动注入
//! `<teammate-message>` 并运行 turn，忙碌时等待当前 turn 结束；teammate
//! 通过 worker 空闲等待与 `send_message` 唤醒实现多轮协作。

mod delivery;
mod error;
mod manager;
mod manager_ops;
mod message;
mod plan;
mod ports;
mod prompt;
mod recipients;
mod requests;
mod runtime;
mod settings;
mod shutdown;
mod shutdown_support;
mod state;
mod task_scope;
mod task_turn;
mod tool_scope;
mod types;
mod validation;
mod worker;

pub use error::TeamError;
pub use manager::DefaultTeamManager;
#[cfg(test)]
pub(crate) use message::{
    format_envelope, format_inbox_prompt, format_initial_prompt, result_content,
};
pub use ports::{TeamFuture, TeamManager};
#[cfg(test)]
pub(crate) use prompt::{teammate_allowed_tools, teammate_settings};
pub use requests::{
    TeamPlanDecision, TeamPlanResolveRequest, TeamPlanSubmitRequest, TeamRequest, TeamRequestDraft,
    TeamRequestInsert, TeamRequestKind, TeamRequestResolution, TeamRequestStatus,
    TeamShutdownOutcome, TeamShutdownRequest, TeamShutdownResponseRequest,
};
pub use runtime::TeamRuntime;
pub use settings::{
    DEFAULT_TEAM_AUTO_CLAIM_TASKS, DEFAULT_TEAM_IDLE_POLL_MS, DEFAULT_TEAM_MAX_MEMBERS,
    DEFAULT_TEAM_MAX_MESSAGE_CHARS, DEFAULT_TEAM_MAX_MODEL_CALLS, DEFAULT_TEAM_PERMISSION_BUBBLING,
    DEFAULT_TEAM_PLAN_APPROVAL_TIMEOUT_MS, DEFAULT_TEAM_SHUTDOWN_GRACE_MS, MAX_TEAM_IDLE_POLL_MS,
    MAX_TEAM_MAX_MEMBERS, MAX_TEAM_MAX_MESSAGE_CHARS, MAX_TEAM_MAX_MODEL_CALLS,
    MAX_TEAM_PLAN_APPROVAL_TIMEOUT_MS, MAX_TEAM_SHUTDOWN_GRACE_MS, MIN_TEAM_IDLE_POLL_MS,
    MIN_TEAM_MAX_MESSAGE_CHARS, MIN_TEAM_PLAN_APPROVAL_TIMEOUT_MS, MIN_TEAM_SHUTDOWN_GRACE_MS,
    TeamSettings,
};
pub use types::{
    MAX_TEAM_INBOX_BATCH, MAX_TEAM_MEMBER_NAME_CHARS, MAX_TEAM_PROMPT_CHARS, MAX_TEAM_ROLE_CHARS,
    TEAM_BROADCAST_TARGET, TEAM_LEAD_ALIAS, TEAM_LEAD_NAME, Team, TeamDraft, TeamMember,
    TeamMemberDraft, TeamMemberInsert, TeamMemberStatus, TeamMembership, TeamMessage,
    TeamMessageDraft, TeamMessageKind, TeamMessagePriority, TeamRoster, TeamSendReceipt,
    TeamSendRequest, TeamSpawnRequest, is_lead_target,
};
