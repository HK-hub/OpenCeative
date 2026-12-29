//! `merge_worktree` 工具：把 worktree 分支合并到当前仓库分支。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::map_worktree_error;
use crate::harness::worktree::{MergeWorktreeRequest, WorktreeManager};

#[derive(Debug, Clone, Deserialize)]
struct MergeWorktreeArgs {
    name: String,
}

/// 合并 worktree 分支工具。
pub struct MergeWorktreeTool {
    manager: Arc<dyn WorktreeManager>,
}

impl MergeWorktreeTool {
    /// 使用工作树管理器端口创建工具。
    pub fn new(manager: &Arc<dyn WorktreeManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for MergeWorktreeTool {
    fn name(&self) -> &str {
        tool_names::MERGE_WORKTREE
    }

    fn description(&self) -> &str {
        "将指定 worktree 的分支合并到当前仓库分支（git merge --no-ff --no-edit）；发生冲突时自动 abort 并返回错误。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"name": {"type": "string", "minLength": 1}},
            "required": ["name"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::High
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: MergeWorktreeArgs = parse_arguments(arguments)?;
            let outcome = self
                .manager
                .merge(MergeWorktreeRequest {
                    cwd: context.cwd.clone(),
                    name: args.name.trim().to_owned(),
                })
                .await
                .map_err(map_worktree_error)?;
            let status = if outcome.merged {
                "已合并"
            } else {
                "已是最新（无需合并）"
            };
            let commit = outcome.commit.as_deref().unwrap_or("unknown");
            Ok(ToolOutput::success(format!(
                "{status}：name={} branch={} commit={commit}",
                outcome.record.name, outcome.record.branch
            )))
        })
    }
}
