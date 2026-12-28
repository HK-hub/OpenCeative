//! `shutdown_response` 工具：teammate 批准或拒绝协作式关闭请求。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{format, map_team_error, require_session, upgrade_manager};
use crate::harness::team::{TeamManager, TeamShutdownResponseRequest};

const EMPTY_REQUEST: &str = "request_id 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct ShutdownResponseArgs {
    request_id: String,
    approve: bool,
    reason: Option<String>,
}

/// 响应关闭请求工具（teammate 专用）。
pub struct ShutdownResponseTool {
    manager: Weak<dyn TeamManager>,
}

impl ShutdownResponseTool {
    /// 以团队管理器弱引用创建工具。
    pub fn new(manager: &Arc<dyn TeamManager>) -> Self {
        Self {
            manager: Arc::downgrade(manager),
        }
    }
}

impl Tool for ShutdownResponseTool {
    fn name(&self) -> &str {
        tool_names::SHUTDOWN_RESPONSE
    }

    fn description(&self) -> &str {
        "响应 lead 发来的 shutdown_request：approve=true 表示完成当前工作后优雅退出；approve=false 必须提供 reason 并继续工作。只能响应当前 teammate 收到的待处理请求。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "request_id": { "type": "string", "minLength": 1, "description": "shutdown_request 中的 request_id" },
                "approve": { "type": "boolean", "description": "是否批准关闭" },
                "reason": { "type": "string", "description": "拒绝关闭时必填的原因" }
            },
            "required": ["request_id", "approve"],
            "additionalProperties": false
        })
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
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let session_id = require_session(context)?;
            let args: ShutdownResponseArgs = parse_arguments(arguments)?;
            let request_id = args.request_id.trim().to_owned();
            if request_id.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_REQUEST.to_owned()));
            }
            let manager = upgrade_manager(&self.manager)?;
            let outcome = manager
                .respond_shutdown(TeamShutdownResponseRequest {
                    session_id,
                    request_id,
                    approve: args.approve,
                    reason: args.reason,
                })
                .await
                .map_err(map_team_error)?;
            Ok(ToolOutput::success(format::render_shutdown_response(
                &outcome,
            )))
        })
    }
}
