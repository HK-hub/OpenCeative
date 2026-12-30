//! `update_goal` 工具：模型报告目标完成、阻塞或暂停。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, GoalStatus, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::create::goal_error_output;
use super::ensure_top_level;
use crate::harness::goal::{GoalAgentUpdateRequest, GoalManager};

const NO_SESSION: &str = "目标工具需要会话上下文";
const INVALID_STATUS: &str = "status 仅允许 complete/blocked/paused";

#[derive(Debug, Clone, Deserialize)]
struct UpdateGoalArgs {
    status: String,
    #[serde(default)]
    reason: Option<String>,
}

/// 更新目标状态的工具。
pub struct UpdateGoalTool {
    goals: Arc<dyn GoalManager>,
}

impl UpdateGoalTool {
    /// 使用目标管理端口创建工具。
    pub fn new(goals: Arc<dyn GoalManager>) -> Self {
        Self { goals }
    }
}

impl Tool for UpdateGoalTool {
    fn name(&self) -> &str {
        tool_names::UPDATE_GOAL
    }

    fn description(&self) -> &str {
        "更新当前会话目标状态：仅在目标真正达成时使用 status=complete；无法继续时使用 status=blocked 并必须提供 reason（需先完成若干目标轮次）；仅当用户明确要求暂停时使用 status=paused。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "status": {
                    "type": "string",
                    "enum": ["complete", "blocked", "paused"],
                    "description": "目标新状态"
                },
                "reason": {
                    "type": "string",
                    "description": "状态原因；blocked 时必填，最多 500 字符"
                }
            },
            "required": ["status"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            if let Err(output) = ensure_top_level(context) {
                return Ok(output);
            }
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))?;
            let args: UpdateGoalArgs = parse_arguments(arguments)?;
            let Some(status) = GoalStatus::parse(args.status.trim()) else {
                return Ok(ToolOutput::error(INVALID_STATUS));
            };
            let request = GoalAgentUpdateRequest {
                session_id,
                status,
                reason: args.reason,
                settings: context.settings.goal,
            };
            match self.goals.update_from_agent(request).await {
                Ok(goal) => {
                    let text = serde_json::to_string(&goal)
                        .map_err(|error| ToolError::Goal(error.to_string()))?;
                    Ok(ToolOutput::success(text))
                }
                Err(error) => Ok(goal_error_output(error)),
            }
        })
    }
}
