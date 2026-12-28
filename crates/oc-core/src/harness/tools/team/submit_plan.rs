//! `submit_plan` 工具：teammate 提交计划并阻塞等待 lead 审批。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{format, map_team_error, require_session, upgrade_manager};
use crate::harness::team::{MAX_TEAM_MAX_MESSAGE_CHARS, TeamManager, TeamPlanSubmitRequest};

const EMPTY_PLAN: &str = "计划内容 plan 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct SubmitPlanArgs {
    plan: String,
    summary: Option<String>,
}

/// 提交计划审批工具（teammate 专用）。
pub struct SubmitPlanTool {
    manager: Weak<dyn TeamManager>,
}

impl SubmitPlanTool {
    /// 以团队管理器弱引用创建工具。
    pub fn new(manager: &Arc<dyn TeamManager>) -> Self {
        Self {
            manager: Arc::downgrade(manager),
        }
    }
}

impl Tool for SubmitPlanTool {
    fn name(&self) -> &str {
        tool_names::SUBMIT_PLAN
    }

    fn description(&self) -> &str {
        "向团队 lead 提交计划并等待明确批准。本工具会阻塞直到 lead 调用 plan_approval_response 或超时/取消；批准前不要执行计划中的修改，被拒绝时按反馈修订后可重新提交。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "plan": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_TEAM_MAX_MESSAGE_CHARS,
                    "description": "完整、可执行的计划正文"
                },
                "summary": { "type": "string", "description": "可选计划摘要" }
            },
            "required": ["plan"],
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
            let args: SubmitPlanArgs = parse_arguments(arguments)?;
            if args.plan.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_PLAN.to_owned()));
            }
            let manager = upgrade_manager(&self.manager)?;
            let decision = manager
                .submit_plan(
                    TeamPlanSubmitRequest {
                        session_id,
                        summary: args.summary,
                        plan: args.plan,
                    },
                    context.cancel.clone(),
                )
                .await
                .map_err(map_team_error)?;
            Ok(ToolOutput::success(format::render_plan_decision(
                &decision, false,
            )))
        })
    }
}
