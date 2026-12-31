//! `create_worktree` 工具：创建 Git worktree 并可选绑定 pending 任务。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::{map_worktree_error, require_session};
use crate::harness::hooks::{HookEvent, HookPayload, WorktreePayload};
use crate::harness::worktree::{CreateWorktreeRequest, MAX_WORKTREE_NAME_CHARS, WorktreeManager};

const EMPTY_NAME: &str = "worktree 名称 name 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct CreateWorktreeArgs {
    name: String,
    #[serde(default)]
    task_id: Option<String>,
}

/// 创建 worktree 工具。
pub struct CreateWorktreeTool {
    manager: Arc<dyn WorktreeManager>,
}

impl CreateWorktreeTool {
    /// 使用工作树管理器端口创建工具。
    pub fn new(manager: &Arc<dyn WorktreeManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for CreateWorktreeTool {
    fn name(&self) -> &str {
        tool_names::CREATE_WORKTREE
    }

    fn description(&self) -> &str {
        "创建任务级 Git worktree（目录 <repo_root>/.opencreative/worktrees/<name>，分支 oc-wt/<name>，基于当前 HEAD）。提供 task_id 时把 pending 任务绑定到该 worktree（绑定不改变任务状态），队友认领该任务后会在隔离目录中执行。仅 lead/主会话可用。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_WORKTREE_NAME_CHARS,
                    "pattern": "^[A-Za-z0-9._-]+$",
                    "description": "worktree 名称（仅字母、数字、点、下划线、短横线）"
                },
                "task_id": {"type": "string", "description": "可选：要绑定的 pending 任务 id"}
            },
            "required": ["name"],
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
            let session_id = require_session(context)?;
            let args: CreateWorktreeArgs = parse_arguments(arguments)?;
            let name = args.name.trim().to_owned();
            if name.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_NAME.to_owned()));
            }
            let task_id = args
                .task_id
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            let payload = WorktreePayload {
                name: name.clone(),
                task_id: task_id.clone(),
                ..WorktreePayload::default()
            };
            let outcome = context
                .dispatch_hook(HookEvent::WorktreeCreate, HookPayload::Worktree(payload))
                .await;
            if let Some(reason) = outcome.block_reason() {
                return Err(ToolError::HookBlocked(reason.to_owned()));
            }
            let record = self
                .manager
                .create(CreateWorktreeRequest {
                    cwd: context.cwd.clone(),
                    board_session_id: session_id,
                    name,
                    task_id,
                })
                .await
                .map_err(map_worktree_error)?;
            let mut message = format!(
                "已创建 worktree：name={} path={} branch={} base={}@{}",
                record.name, record.path, record.branch, record.base_branch, record.base_commit
            );
            if let Some(task_id) = &record.task_id {
                message.push_str(&format!("；已绑定任务 {task_id}（任务状态保持 pending）"));
            }
            Ok(ToolOutput::success(message))
        })
    }
}
