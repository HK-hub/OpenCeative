//! `get_goal` 工具：读取当前会话目标状态。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use super::ensure_top_level;
use crate::harness::goal::GoalManager;

const NO_SESSION: &str = "目标工具需要会话上下文";

/// 读取当前会话目标的工具。
pub struct GetGoalTool {
    goals: Arc<dyn GoalManager>,
}

impl GetGoalTool {
    /// 使用目标管理端口创建工具。
    pub fn new(goals: Arc<dyn GoalManager>) -> Self {
        Self { goals }
    }
}

impl Tool for GetGoalTool {
    fn name(&self) -> &str {
        tool_names::GET_GOAL
    }

    fn description(&self) -> &str {
        "读取当前会话目标的 objective、状态、轮次/token 用量与最近原因；返回 JSON（无目标时 goal 为 null）。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        })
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
            if let Err(output) = ensure_top_level(context) {
                return Ok(output);
            }
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))?;
            let goal = self
                .goals
                .get(&session_id)
                .await
                .map_err(|error| ToolError::Goal(error.to_string()))?;
            let payload = match goal {
                Some(goal) => json!({ "goal": goal }),
                None => json!({ "goal": null }),
            };
            let text = serde_json::to_string(&payload)
                .map_err(|error| ToolError::Goal(error.to_string()))?;
            Ok(ToolOutput::success(text))
        })
    }
}
