//! `task_update` 工具：按 expected_revision 做 CAS 状态流转（owner/lead 权限）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::domain::repositories::TaskRepository;
use crate::harness::hooks::{HookEvent, HookPayload, TaskPayload};
use crate::harness::tasks::{TaskOwner, TaskStatus, TaskStatusOutcome, TaskUpdateRequest};

const NO_SESSION: &str = "任务工具需要会话上下文";
const UPDATED_PREFIX: &str = "已更新任务：";
const EMPTY_ID: &str = "任务 id 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct TaskUpdateArgs {
    id: String,
    status: String,
    expected_revision: u64,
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
        "更新任务状态（pending/in_progress/completed），必须携带 task_get/task_list 中的 expected_revision 做 CAS 校验；认领任务优先使用 task_claim；只有任务 owner 或团队 lead 可以完成/释放/重开任务；依赖未完成时不能开始或完成。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "任务 id"},
                "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]},
                "expected_revision": {"type": "integer", "minimum": 1, "description": "读取任务时看到的 revision"}
            },
            "required": ["id", "status", "expected_revision"],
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
            let task_id = args.id.trim().to_owned();
            if task_id.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
            }
            let status = TaskStatus::parse(&args.status).ok_or_else(|| {
                ToolError::InvalidArguments(format!("未知任务状态：{}", args.status))
            })?;
            if status == TaskStatus::Completed {
                let current = self.tasks.get(&session_id, &task_id).await.ok().flatten();
                let payload = TaskPayload {
                    task_id: Some(task_id.clone()),
                    subject: current
                        .as_ref()
                        .map(|task| task.subject.clone())
                        .unwrap_or_default(),
                    description: current
                        .as_ref()
                        .map(|task| task.description.clone())
                        .filter(|description| !description.is_empty()),
                    blocked_by: current
                        .as_ref()
                        .map(|task| task.blocked_by.clone())
                        .unwrap_or_default(),
                    status: Some(TaskStatus::Completed.as_str().to_owned()),
                    revision: Some(args.expected_revision),
                };
                let outcome = context
                    .dispatch_hook(HookEvent::TaskCompleted, HookPayload::Task(payload))
                    .await;
                if let Some(reason) = outcome.block_reason() {
                    return Err(ToolError::HookBlocked(reason.to_owned()));
                }
            }
            let outcome = self
                .tasks
                .update_status(TaskUpdateRequest {
                    board_session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    status,
                    actor: TaskOwner::new(session_id, None),
                    expected_revision: args.expected_revision,
                })
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            render_outcome(outcome, &task_id)
        })
    }
}

fn render_outcome(outcome: TaskStatusOutcome, task_id: &str) -> Result<ToolOutput, ToolError> {
    match outcome {
        TaskStatusOutcome::Updated(task) => Ok(ToolOutput::success(format!(
            "{UPDATED_PREFIX}id={} status={} revision={}",
            task.id,
            task.status.as_str(),
            task.revision
        ))),
        TaskStatusOutcome::NotFound => Err(ToolError::InvalidArguments(format!(
            "任务不存在：{task_id}"
        ))),
        TaskStatusOutcome::RevisionConflict { current } => {
            Err(ToolError::InvalidArguments(format!(
                "任务版本冲突：id={} 当前 revision 为 {}，请先 task_get 后重试",
                current.id, current.revision
            )))
        }
        TaskStatusOutcome::InvalidTransition { from, to } => Err(ToolError::InvalidArguments(
            format!("不能从 {} 流转到 {}", from.as_str(), to.as_str()),
        )),
        TaskStatusOutcome::NotOwner { .. } => Err(ToolError::InvalidArguments(
            "只有任务负责人或团队 lead 可以更新任务状态".to_owned(),
        )),
        TaskStatusOutcome::Blocked { task, missing } => Err(ToolError::InvalidArguments(format!(
            "任务 {} 仍被阻塞，未完成依赖：{missing:?}",
            task.id
        ))),
        TaskStatusOutcome::OwnerBusy { task } => Err(ToolError::InvalidArguments(format!(
            "当前已有未完成任务，不能同时开始另一个任务：id={}",
            task.id
        ))),
    }
}
