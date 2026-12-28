//! Agent Teams 工具类别：`spawn_teammate` / `send_message` / `check_inbox` / `team_list`。
//!
//! 工具以 `Weak` 持有 `TeamManager`，避免与团队运行时持有的工具注册表形成引用环。

use std::sync::{Arc, Weak};

use crate::harness::team::{TeamError, TeamManager};

use super::contract::{ToolContext, ToolError};

mod check_inbox;
mod format;
mod list;
mod send_message;
mod spawn;

pub use check_inbox::CheckInboxTool;
pub use list::TeamListTool;
pub use send_message::SendMessageTool;
pub use spawn::SpawnTeammateTool;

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
        | TeamError::SessionNotFound(_) => ToolError::InvalidArguments(error.to_string()),
        other => ToolError::Team(other.to_string()),
    }
}
