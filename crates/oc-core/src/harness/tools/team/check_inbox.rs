//! `check_inbox` 工具：读取并消费当前会话的待处理团队邮箱消息。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::Value;

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::check_cancelled;
use super::{format, map_team_error, require_session, upgrade_manager};
use crate::harness::team::TeamManager;

/// 团队邮箱消费工具。
pub struct CheckInboxTool {
    manager: Weak<dyn TeamManager>,
}

impl CheckInboxTool {
    /// 以团队管理器弱引用创建工具。
    pub fn new(manager: &Arc<dyn TeamManager>) -> Self {
        Self {
            manager: Arc::downgrade(manager),
        }
    }
}

impl Tool for CheckInboxTool {
    fn name(&self) -> &str {
        tool_names::CHECK_INBOX
    }

    fn description(&self) -> &str {
        "读取并消费当前会话的待处理团队邮箱消息。团队消息通常会自动注入到会话；当你在活动 turn 中需要主动查看是否有排队消息时可调用本工具。"
    }

    fn parameters_schema(&self) -> Value {
        serde_json::json!({"type": "object", "properties": {}, "additionalProperties": false})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
            network: false,
            process: false,
        }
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
            let messages = manager
                .check_inbox(&session_id)
                .await
                .map_err(map_team_error)?;
            Ok(ToolOutput::success(format::render_inbox(&messages)))
        })
    }
}
