//! `task_claim` 工具：认领指定任务或自动认领下一个可执行任务。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::domain::repositories::TaskRepository;
use crate::harness::tasks::{TaskClaimOutcome, TaskClaimRequest, TaskOwner};

const NO_SESSION: &str = "任务工具需要会话上下文";
const EMPTY_ID: &str = "任务 id 不能为空";
const EXPECTED_REVISION_REQUIRED: &str = "认领指定任务时必须提供 expected_revision 做 CAS 校验";
const CLAIMED_PREFIX: &str = "已认领任务：";
const NO_AVAILABLE_TASK: &str = "当前没有可认领的任务";

#[derive(Debug, Clone, Deserialize)]
struct TaskClaimArgs {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    expected_revision: Option<u64>,
}

/// 任务认领工具。
pub struct TaskClaimTool {
    tasks: Arc<dyn TaskRepository>,
}

impl TaskClaimTool {
    /// 使用任务仓储端口创建工具。
    pub fn new(tasks: Arc<dyn TaskRepository>) -> Self {
        Self { tasks }
    }
}

impl Tool for TaskClaimTool {
    fn name(&self) -> &str {
        tool_names::TASK_CLAIM
    }

    fn description(&self) -> &str {
        "认领共享任务板上的任务：提供 id 时必须同时提供 expected_revision 做 CAS 认领；省略 id 时自动领取第一个 pending、无 owner 且依赖已完成的未认领任务。同一 agent 同时只能持有一个未完成任务。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "要认领的任务 id；省略时自动领取下一个可认领任务"},
                "expected_revision": {"type": "integer", "minimum": 1, "description": "指定任务时必须提供最新 revision"}
            },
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
            let args: TaskClaimArgs = parse_arguments(arguments)?;
            let task_id = match args.id {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            if task_id.is_some() && args.expected_revision.is_none() {
                return Err(ToolError::InvalidArguments(
                    EXPECTED_REVISION_REQUIRED.to_owned(),
                ));
            }
            let requested = task_id.clone();
            let outcome = self
                .tasks
                .claim(TaskClaimRequest {
                    board_session_id: session_id.clone(),
                    task_id,
                    owner: TaskOwner::new(session_id, None),
                    expected_revision: args.expected_revision,
                })
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            render_outcome(outcome, requested.as_deref())
        })
    }
}

fn render_outcome(
    outcome: TaskClaimOutcome,
    requested: Option<&str>,
) -> Result<ToolOutput, ToolError> {
    match outcome {
        TaskClaimOutcome::Claimed(task) => Ok(ToolOutput::success(format!(
            "{CLAIMED_PREFIX}id={} revision={} subject={}",
            task.id, task.revision, task.subject
        ))),
        TaskClaimOutcome::NoAvailableTask => Ok(ToolOutput::success(NO_AVAILABLE_TASK)),
        TaskClaimOutcome::NotFound => Err(ToolError::InvalidArguments(format!(
            "任务不存在：{}",
            requested.unwrap_or_default()
        ))),
        TaskClaimOutcome::RevisionConflict { current } => {
            Err(ToolError::InvalidArguments(format!(
                "任务版本冲突：id={} 当前 revision 为 {}，请先 task_get 后重试",
                current.id, current.revision
            )))
        }
        TaskClaimOutcome::AlreadyOwned { task } => {
            let owner = task
                .owner
                .as_ref()
                .map(|owner| owner.label().to_owned())
                .unwrap_or_default();
            Err(ToolError::InvalidArguments(format!(
                "任务已被 {owner} 认领：id={}",
                task.id
            )))
        }
        TaskClaimOutcome::NotPending { task } => Err(ToolError::InvalidArguments(format!(
            "任务当前状态为 {}，只有 pending 任务可以被认领：id={}",
            task.status.as_str(),
            task.id
        ))),
        TaskClaimOutcome::Blocked { task, missing } => Err(ToolError::InvalidArguments(format!(
            "任务 {} 仍被阻塞，未完成依赖：{missing:?}",
            task.id
        ))),
        TaskClaimOutcome::OwnerBusy { task } => Err(ToolError::InvalidArguments(format!(
            "当前已有未完成任务，先完成或释放后再认领：id={}",
            task.id
        ))),
    }
}
