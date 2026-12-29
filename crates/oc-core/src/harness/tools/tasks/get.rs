//! `task_get` 工具：读取单条任务的完整详情（状态、revision、owner、依赖与描述）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::domain::repositories::TaskRepository;

const NO_SESSION: &str = "任务工具需要会话上下文";
const DETAIL_HEADER: &str = "任务详情：\n";
const EMPTY_DESCRIPTION: &str = "(无描述)";
const NO_DEPENDENCIES: &str = "(无依赖)";
const UNASSIGNED: &str = "(未认领)";
const MAIN_WORKSPACE: &str = "(主工作区)";

#[derive(Debug, Clone, Deserialize)]
struct TaskGetArgs {
    id: String,
}

/// 任务详情工具。
pub struct TaskGetTool {
    tasks: Arc<dyn TaskRepository>,
}

impl TaskGetTool {
    /// 使用任务仓储端口创建工具。
    pub fn new(tasks: Arc<dyn TaskRepository>) -> Self {
        Self { tasks }
    }
}

impl Tool for TaskGetTool {
    fn name(&self) -> &str {
        tool_names::TASK_GET
    }

    fn description(&self) -> &str {
        "按 id 读取单条任务的完整信息（状态、revision、owner、依赖、描述），用于认领或推进前确认细节。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"id": {"type": "string", "description": "任务 id"}},
            "required": ["id"],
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
            let args: TaskGetArgs = parse_arguments(arguments)?;
            let task = self
                .tasks
                .get(&session_id, args.id.trim())
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            let Some(task) = task else {
                return Ok(ToolOutput::error(format!("任务不存在：{}", args.id)));
            };
            let description = if task.description.trim().is_empty() {
                EMPTY_DESCRIPTION
            } else {
                task.description.trim()
            };
            let dependencies = if task.blocked_by.is_empty() {
                NO_DEPENDENCIES.to_owned()
            } else {
                task.blocked_by.join(", ")
            };
            let owner = task
                .owner
                .as_ref()
                .map_or(UNASSIGNED, |owner| owner.label());
            let worktree = task.worktree.as_deref().unwrap_or(MAIN_WORKSPACE);
            Ok(ToolOutput::success(format!(
                "{DETAIL_HEADER}- id: {}\n- subject: {}\n- status: {}\n- revision: {}\n- owner: {owner}\n- worktree: {worktree}\n- blocked_by: {}\n- description: {}",
                task.id,
                task.subject,
                task.status.as_str(),
                task.revision,
                dependencies,
                description
            )))
        })
    }
}
