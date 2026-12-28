//! `task_update` 工具：推进任务状态（受依赖阻塞约束）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::domain::repositories::TaskRepository;
use crate::harness::tasks::{TaskStatus, ensure_transition};

const NO_SESSION: &str = "任务工具需要会话上下文";
const UPDATED_PREFIX: &str = "已更新任务：";

#[derive(Debug, Clone, Deserialize)]
struct TaskUpdateArgs {
    id: String,
    status: String,
}

/// 任务状态更新工具。
pub struct TaskUpdateTool {
    tasks: Arc<dyn TaskRepository>,
}

impl TaskUpdateTool {
    /// 使用任务仓储端口创建工具。
    pub fn new(tasks: Arc<dyn TaskRepository>) -> Self {
        Self { tasks }
    }
}

impl Tool for TaskUpdateTool {
    fn name(&self) -> &str {
        tool_names::TASK_UPDATE
    }

    fn description(&self) -> &str {
        "更新任务状态（pending/in_progress/completed）；依赖未完成时不能进入 in_progress 或 completed。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "任务 id"},
                "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]}
            },
            "required": ["id", "status"],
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
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))?;
            let args: TaskUpdateArgs = parse_arguments(arguments)?;
            let status = TaskStatus::parse(&args.status).ok_or_else(|| {
                ToolError::InvalidArguments(format!("未知任务状态：{}", args.status))
            })?;
            let tasks = self
                .tasks
                .list(&session_id)
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            let current = tasks
                .iter()
                .find(|task| task.id == args.id)
                .ok_or_else(|| ToolError::InvalidArguments(format!("任务不存在：{}", args.id)))?;
            ensure_transition(current, &tasks, status)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            let updated = self
                .tasks
                .update_status(&session_id, &args.id, status)
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?
                .ok_or_else(|| ToolError::InvalidArguments(format!("任务不存在：{}", args.id)))?;
            Ok(ToolOutput::success(format!(
                "{UPDATED_PREFIX}id={} status={}",
                updated.id,
                updated.status.as_str()
            )))
        })
    }
}
