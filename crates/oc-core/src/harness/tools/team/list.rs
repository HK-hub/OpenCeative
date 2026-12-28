//! `team_list` 工具：列出当前团队的 lead 与成员。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::Value;

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use super::{format, map_team_error, require_session, upgrade_manager};
use crate::harness::team::TeamManager;

/// 团队成员列表工具。
pub struct TeamListTool {
    manager: Weak<dyn TeamManager>,
}

impl TeamListTool {
    /// 以团队管理器弱引用创建工具。
    pub fn new(manager: &Arc<dyn TeamManager>) -> Self {
        Self {
            manager: Arc::downgrade(manager),
        }
    }
}

impl Tool for TeamListTool {
    fn name(&self) -> &str {
        tool_names::TEAM_LIST
    }

    fn description(&self) -> &str {
        "列出当前团队的 lead、成员名称、角色、状态与会话标识，用于发现可通信的队友。"
    }

    fn parameters_schema(&self) -> Value {
        serde_json::json!({"type": "object", "properties": {}, "additionalProperties": false})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let session_id = require_session(context)?;
            let manager = upgrade_manager(&self.manager)?;
            let roster = manager.roster(&session_id).await.map_err(map_team_error)?;
            Ok(ToolOutput::success(format::render_roster(
                &roster,
                &session_id,
            )))
        })
    }
}
