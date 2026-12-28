//! `shutdown_teammate` 工具：lead 向 teammate 发起协作式关闭并等待结果。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{format, map_team_error, require_session, upgrade_manager};
use crate::harness::team::{TeamManager, TeamShutdownRequest};

const EMPTY_TO: &str = "目标成员 to 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct ShutdownTeammateArgs {
    to: String,
    reason: Option<String>,
}

/// 协作式关闭 teammate 工具（lead 专用）。
pub struct ShutdownTeammateTool {
    manager: Weak<dyn TeamManager>,
}

impl ShutdownTeammateTool {
    /// 以团队管理器弱引用创建工具。
    pub fn new(manager: &Arc<dyn TeamManager>) -> Self {
        Self {
            manager: Arc::downgrade(manager),
        }
    }
}

impl Tool for ShutdownTeammateTool {
    fn name(&self) -> &str {
        tool_names::SHUTDOWN_TEAMMATE
    }

    fn description(&self) -> &str {
        "仅团队 lead 可用：请求指定 teammate 协作式关闭并阻塞等待结果。teammate 会收到 shutdown_request 并可用 shutdown_response 批准或带理由拒绝；未在宽限期内响应会被强制停止。不要用 send_message 代替本工具。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "to": { "type": "string", "minLength": 1, "description": "要关闭的 teammate 名称" },
                "reason": { "type": "string", "description": "可选关闭原因" }
            },
            "required": ["to"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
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
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let lead_session_id = require_session(context)?;
            let args: ShutdownTeammateArgs = parse_arguments(arguments)?;
            let to = args.to.trim().to_owned();
            if to.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_TO.to_owned()));
            }
            let manager = upgrade_manager(&self.manager)?;
            let outcome = manager
                .request_shutdown(
                    TeamShutdownRequest {
                        lead_session_id,
                        target_name: to.clone(),
                        reason: args.reason,
                    },
                    context.cancel.clone(),
                )
                .await
                .map_err(map_team_error)?;
            Ok(ToolOutput::success(format::render_shutdown_outcome(
                &to, &outcome,
            )))
        })
    }
}
