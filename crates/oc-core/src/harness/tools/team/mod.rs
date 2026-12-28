//! Agent Teams 工具类别：spawn/send/inbox/roster 与 shutdown/plan approval 协议工具。
//!
//! 工具以 `Weak` 持有 `TeamManager`，避免与团队运行时持有的工具注册表形成引用环。

use std::sync::{Arc, Weak};

use crate::harness::team::{TeamError, TeamManager};

use super::contract::{ToolContext, ToolError};

mod check_inbox;
mod format;
mod list;
mod plan_approval_response;
mod send_message;
mod shutdown_response;
mod shutdown_teammate;
mod spawn;
mod submit_plan;

pub use check_inbox::CheckInboxTool;
pub use list::TeamListTool;
pub use plan_approval_response::PlanApprovalResponseTool;
pub use send_message::SendMessageTool;
pub use shutdown_response::ShutdownResponseTool;
pub use shutdown_teammate::ShutdownTeammateTool;
pub use spawn::SpawnTeammateTool;
pub use submit_plan::SubmitPlanTool;

const NO_SESSION: &str = "团队工具需要会话上下文";
const MANAGER_UNAVAILABLE: &str = "团队管理器不可用";

pub(super) fn require_session(context: &ToolContext) -> Result<String, ToolError> {
    context
        .session_id
        .clone()
        .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))
}

pub(super) fn upgrade_manager(
    manager: &Weak<dyn TeamManager>,
) -> Result<Arc<dyn TeamManager>, ToolError> {
    manager
        .upgrade()
        .ok_or_else(|| ToolError::Team(MANAGER_UNAVAILABLE.to_owned()))
}

pub(super) fn map_team_error(error: TeamError) -> ToolError {
    match error {
        TeamError::Cancelled => ToolError::Cancelled,
        TeamError::InvalidRequest(_)
        | TeamError::RootSessionRequired(_)
        | TeamError::LeadRequired(_)
        | TeamError::ReservedName(_)
        | TeamError::NameTaken(_)
        | TeamError::MemberLimit(_)
        | TeamError::NoTeam
        | TeamError::NotInTeam(_)
        | TeamError::UnknownRecipient(_)
        | TeamError::CannotMessageSelf
        | TeamError::MemberNotActive(_)
        | TeamError::SessionNotFound(_)
        | TeamError::RequestNotFound(_)
        | TeamError::RequestPending
        | TeamError::RequestNotPending(_)
        | TeamError::RequestExpired(_) => ToolError::InvalidArguments(error.to_string()),
        other => ToolError::Team(other.to_string()),
    }
}
