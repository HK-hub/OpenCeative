//! `task_list` 工具：列出会话任务板（含状态、revision、owner 与依赖）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use crate::domain::repositories::TaskRepository;

const NO_SESSION: &str = "任务工具需要会话上下文";
const EMPTY_LIST: &str = "当前会话没有任务";
const LIST_HEADER: &str = "会话任务：\n";
const UNASSIGNED: &str = "(未认领)";
const MAIN_WORKSPACE: &str = "-";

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
        "列出当前会话/团队任务板的任务，包含状态、revision、owner 与依赖关系；用于查找可认领任务并获取 expected_revision。"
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
                let owner = task
                    .owner
                    .as_ref()
                    .map_or(UNASSIGNED, |owner| owner.label());
                let worktree = task.worktree.as_deref().unwrap_or(MAIN_WORKSPACE);
                let suffix = if task.blocked_by.is_empty() {
                    String::new()
                } else {
                    format!(" [blocked_by: {}]", task.blocked_by.join(", "))
                };
                rendered.push_str(&format!(
                    "- {} | {} | rev={} | owner={} | wt={} | {}{}\n",
                    task.id,
                    task.status.as_str(),
                    task.revision,
                    owner,
                    worktree,
                    task.subject,
                    suffix
                ));
            }
            Ok(ToolOutput::success(rendered))
        })
    }
}
