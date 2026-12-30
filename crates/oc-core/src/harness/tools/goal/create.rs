//! `create_goal` 工具：在用户明确要求时创建会话目标。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::ensure_top_level;
use crate::harness::goal::{GoalError, GoalManager, GoalSetRequest};

const NO_SESSION: &str = "目标工具需要会话上下文";

#[derive(Debug, Clone, Deserialize)]
struct CreateGoalArgs {
    objective: String,
    #[serde(default)]
    max_turns: Option<u32>,
    #[serde(default)]
    token_budget: Option<u64>,
    #[serde(default)]
    request_budget: Option<u64>,
    #[serde(default)]
    active_time_budget_ms: Option<u64>,
}

/// 创建会话目标的工具。
pub struct CreateGoalTool {
    goals: Arc<dyn GoalManager>,
}

impl CreateGoalTool {
    /// 使用目标管理端口创建工具。
    pub fn new(goals: Arc<dyn GoalManager>) -> Self {
        Self { goals }
    }
}

impl Tool for CreateGoalTool {
    fn name(&self) -> &str {
        tool_names::CREATE_GOAL
    }

    fn description(&self) -> &str {
        "仅在用户明确要求设定目标或确认长期任务目标时创建会话目标；已有未完成目标时必须先完成或清除。objective 为必填，可选 max_turns、token_budget、request_budget 与 active_time_budget_ms。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "objective": {
                    "type": "string",
                    "description": "可验证的目标描述（最多 4000 字符）"
                },
                "max_turns": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 200,
                    "description": "目标轮次上限；省略时使用 goal.max_turns 配置"
                },
                "token_budget": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "可选 token 预算；达到后目标进入 budget_limited"
                },
                "request_budget": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "可选模型请求预算；达到后目标进入 budget_limited"
                },
                "active_time_budget_ms": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "可选活跃时间预算（毫秒）；达到后目标进入 budget_limited"
                }
            },
            "required": ["objective"],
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
            let args: CreateGoalArgs = parse_arguments(arguments)?;
            let request = GoalSetRequest {
                session_id,
                objective: args.objective,
                max_turns: args.max_turns,
                token_budget: args.token_budget,
                request_budget: args.request_budget,
                active_time_budget_ms: args.active_time_budget_ms,
                settings: context.settings.goal,
            };
            match self.goals.create_agent_goal(request).await {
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

pub(super) fn goal_error_output(error: GoalError) -> ToolOutput {
    match error {
        GoalError::Store(error) => ToolOutput::error(format!("目标存储错误：{error}")),
        other => ToolOutput::error(other.to_string()),
    }
}
