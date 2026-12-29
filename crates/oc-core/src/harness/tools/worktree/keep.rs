//! `keep_worktree` 工具：保留 worktree（标记 kept，供人工 review/合并）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::{map_worktree_error, require_session};
use crate::harness::worktree::{KeepWorktreeRequest, WorktreeManager};

const EMPTY_NAME: &str = "worktree 名称 name 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct KeepWorktreeArgs {
    name: String,
}

/// 保留 worktree 工具。
pub struct KeepWorktreeTool {
    manager: Arc<dyn WorktreeManager>,
}

impl KeepWorktreeTool {
    /// 使用工作树管理器端口创建工具。
    pub fn new(manager: &Arc<dyn WorktreeManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for KeepWorktreeTool {
    fn name(&self) -> &str {
        tool_names::KEEP_WORKTREE
    }

    fn description(&self) -> &str {
        "保留 worktree 目录与分支（标记 kept），供人工 review 或后续合并；保留后仍可被绑定的任务使用，也可再用 remove_worktree 删除。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"name": {"type": "string", "minLength": 1, "description": "worktree 名称"}},
            "required": ["name"],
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
            let _ = require_session(context)?;
            let args: KeepWorktreeArgs = parse_arguments(arguments)?;
            let name = args.name.trim().to_owned();
            if name.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_NAME.to_owned()));
            }
            let record = self
                .manager
                .keep(KeepWorktreeRequest {
                    cwd: context.cwd.clone(),
                    name,
                })
                .await
                .map_err(map_worktree_error)?;
            Ok(ToolOutput::success(format!(
                "已保留 worktree：name={} branch={} status=kept",
                record.name, record.branch
            )))
        })
    }
}
