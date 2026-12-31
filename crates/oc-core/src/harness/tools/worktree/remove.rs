//! `remove_worktree` 工具：移除 worktree（受 in-progress 与脏工作区保护）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::{map_worktree_error, require_session};
use crate::harness::hooks::{HookEvent, HookPayload, WorktreePayload};
use crate::harness::worktree::{RemoveWorktreeRequest, WorktreeManager};

const EMPTY_NAME: &str = "worktree 名称 name 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct RemoveWorktreeArgs {
    name: String,
    #[serde(default)]
    discard_changes: bool,
}

/// 移除 worktree 工具。
pub struct RemoveWorktreeTool {
    manager: Arc<dyn WorktreeManager>,
}

impl RemoveWorktreeTool {
    /// 使用工作树管理器端口创建工具。
    pub fn new(manager: &Arc<dyn WorktreeManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for RemoveWorktreeTool {
    fn name(&self) -> &str {
        tool_names::REMOVE_WORKTREE
    }

    fn description(&self) -> &str {
        "移除 worktree 目录并删除对应分支。任务正在执行中会拒绝；有未提交文件或领先基础提交的提交时默认拒绝，需要显式 discard_changes=true 才会强制丢弃（或改用 keep_worktree 保留）。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "minLength": 1, "description": "worktree 名称"},
                "discard_changes": {
                    "type": "boolean",
                    "description": "是否丢弃未提交文件与未合并提交（默认 false）"
                }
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
            let _ = require_session(context)?;
            let args: RemoveWorktreeArgs = parse_arguments(arguments)?;
            let name = args.name.trim().to_owned();
            if name.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_NAME.to_owned()));
            }
            let payload = WorktreePayload {
                name: name.clone(),
                discard_changes: Some(args.discard_changes),
                ..WorktreePayload::default()
            };
            let outcome = context
                .dispatch_hook(HookEvent::WorktreeRemove, HookPayload::Worktree(payload))
                .await;
            if let Some(reason) = outcome.block_reason() {
                return Err(ToolError::HookBlocked(reason.to_owned()));
            }
            let record = self
                .manager
                .remove(RemoveWorktreeRequest {
                    cwd: context.cwd.clone(),
                    name,
                    discard_changes: args.discard_changes,
                })
                .await
                .map_err(map_worktree_error)?;
            Ok(ToolOutput::success(format!(
                "已移除 worktree：name={} path={} branch={}",
                record.name, record.path, record.branch
            )))
        })
    }
}
