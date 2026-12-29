//! `task_delete` 工具：删除任务板任务（仍被其他任务依赖时拒绝）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::domain::repositories::TaskRepository;

const NO_SESSION: &str = "任务工具需要会话上下文";
const DELETED: &str = "任务已删除：";
const NOT_FOUND: &str = "任务不存在：";

#[derive(Debug, Deserialize)]
struct TaskDeleteArgs {
    id: String,
}

/// 任务删除工具。
pub struct TaskDeleteTool {
    tasks: Arc<dyn TaskRepository>,
}

impl TaskDeleteTool {
    /// 使用任务仓储端口创建工具。
    pub fn new(tasks: Arc<dyn TaskRepository>) -> Self {
        Self { tasks }
    }
}

impl Tool for TaskDeleteTool {
    fn name(&self) -> &str {
        tool_names::TASK_DELETE
    }

    fn description(&self) -> &str {
        "删除当前任务板中的任务；不存在返回未找到，仍被其他任务依赖时拒绝删除。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "minLength": 1, "description": "任务 id"}
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: TaskDeleteArgs = parse_arguments(arguments)?;
            if args.id.trim().is_empty() {
                return Err(ToolError::InvalidArguments("id 不能为空".to_owned()));
            }
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))?;
            let deleted = self
                .tasks
                .delete(&session_id, &args.id)
                .await
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            Ok(if deleted {
                ToolOutput::success(format!("{DELETED}{}", args.id))
            } else {
                ToolOutput::error(format!("{NOT_FOUND}{}", args.id))
            })
        })
    }
}
