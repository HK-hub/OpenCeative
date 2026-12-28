//! `task_list` 工具：列出会话任务板。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use crate::domain::repositories::TaskRepository;

const NO_SESSION: &str = "任务工具需要会话上下文";
const EMPTY_LIST: &str = "当前会话没有任务";
const LIST_HEADER: &str = "会话任务：\n";

/// 任务列表工具。
pub struct TaskListTool {
    tasks: Arc<dyn TaskRepository>,
}

impl TaskListTool {
    /// 使用任务仓储端口创建工具。
    pub fn new(tasks: Arc<dyn TaskRepository>) -> Self {
        Self { tasks }
    }
}

impl Tool for TaskListTool {
    fn name(&self) -> &str {
        tool_names::TASK_LIST
    }

    fn description(&self) -> &str {
        "列出当前会话的任务及其状态与依赖关系。"
    }

    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {}, "additionalProperties": false})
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
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))?;
            let tasks = self
                .tasks
                .list(&session_id)
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            if tasks.is_empty() {
                return Ok(ToolOutput::success(EMPTY_LIST));
            }
            let mut rendered = String::from(LIST_HEADER);
            for task in tasks {
                let suffix = if task.blocked_by.is_empty() {
                    String::new()
                } else {
                    format!(" [blocked_by: {}]", task.blocked_by.join(", "))
                };
                rendered.push_str(&format!(
                    "- {} | {} | {}{}\n",
                    task.id,
                    task.status.as_str(),
                    task.subject,
                    suffix
                ));
            }
            Ok(ToolOutput::success(rendered))
        })
    }
}
