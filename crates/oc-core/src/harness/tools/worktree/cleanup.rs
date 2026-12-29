//! `cleanup_worktrees` 工具：清理无改动且未保留的 worktree。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use super::map_worktree_error;
use crate::harness::worktree::{CleanupWorktreesRequest, WorktreeManager};

/// 清理 worktree 工具。
pub struct CleanupWorktreesTool {
    manager: Arc<dyn WorktreeManager>,
}

impl CleanupWorktreesTool {
    /// 使用工作树管理器端口创建工具。
    pub fn new(manager: &Arc<dyn WorktreeManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for CleanupWorktreesTool {
    fn name(&self) -> &str {
        tool_names::CLEANUP_WORKTREES
    }

    fn description(&self) -> &str {
        "清理当前仓库中无未提交改动且非 kept 的 active worktree；脏工作区、运行中任务与 kept 记录会被跳过。"
    }

    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {}, "additionalProperties": false})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let outcome = self
                .manager
                .cleanup(CleanupWorktreesRequest {
                    cwd: context.cwd.clone(),
                })
                .await
                .map_err(map_worktree_error)?;
            Ok(ToolOutput::success(format!(
                "清理完成：removed=[{}] skipped=[{}]",
                outcome.removed.join(","),
                outcome.skipped.join(",")
            )))
        })
    }
}
