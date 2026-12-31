//! `task_create` 工具：在会话任务板创建任务（可带依赖）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::domain::repositories::TaskRepository;
use crate::harness::hooks::{HookEvent, HookPayload, TaskPayload};
use crate::harness::tasks::{TaskDraft, TaskStatus, ensure_dependencies_exist, validate_draft};

const NO_SESSION: &str = "任务工具需要会话上下文";
const CREATED_PREFIX: &str = "已创建任务：id=";

#[derive(Debug, Clone, Deserialize)]
struct TaskCreateArgs {
    subject: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    blocked_by: Vec<String>,
}

/// 任务创建工具。
pub struct TaskCreateTool {
    tasks: Arc<dyn TaskRepository>,
}

impl TaskCreateTool {
    /// 使用任务仓储端口创建工具。
    pub fn new(tasks: Arc<dyn TaskRepository>) -> Self {
        Self { tasks }
    }
}

impl Tool for TaskCreateTool {
    fn name(&self) -> &str {
        tool_names::TASK_CREATE
    }

    fn description(&self) -> &str {
        "在会话任务板创建一条任务，可用 blocked_by 声明必须先完成的依赖任务；用于多步骤工作的显式跟踪。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "subject": {"type": "string", "description": "任务标题"},
                "description": {"type": "string", "description": "补充说明"},
                "blocked_by": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "依赖的任务 id（全部完成后才能开始）"
                }
            },
            "required": ["subject"],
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
            let args: TaskCreateArgs = parse_arguments(arguments)?;
            let draft = TaskDraft {
                subject: args.subject,
                description: args.description,
                blocked_by: args.blocked_by,
            };
            validate_draft(&draft)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            let existing = self
                .tasks
                .list(&session_id)
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            ensure_dependencies_exist(&draft, &existing)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            let payload = TaskPayload {
                task_id: None,
                subject: draft.subject.clone(),
                description: (!draft.description.is_empty()).then(|| draft.description.clone()),
                blocked_by: draft.blocked_by.clone(),
                status: Some(TaskStatus::Pending.as_str().to_owned()),
                revision: None,
            };
            let outcome = context
                .dispatch_hook(HookEvent::TaskCreated, HookPayload::Task(payload))
                .await;
            if let Some(reason) = outcome.block_reason() {
                return Err(ToolError::HookBlocked(reason.to_owned()));
            }
            let task = self
                .tasks
                .create(&session_id, draft)
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            Ok(ToolOutput::success(format!(
                "{CREATED_PREFIX}{} revision={} subject={}",
                task.id, task.revision, task.subject
            )))
        })
    }
}
