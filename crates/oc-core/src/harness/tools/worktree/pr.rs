//! `create_worktree_pr` 工具：通过 `gh` 创建 Pull Request。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::map_worktree_error;
use crate::harness::worktree::{CreateWorktreePrRequest, WorktreeManager};

const MAX_PR_BODY_CHARS: usize = 16_000;

#[derive(Debug, Clone, Deserialize)]
struct CreatePrArgs {
    name: String,
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    base_branch: Option<String>,
}

/// 创建 Pull Request 工具。
pub struct CreateWorktreePrTool {
    manager: Arc<dyn WorktreeManager>,
}

impl CreateWorktreePrTool {
    /// 使用工作树管理器端口创建工具。
    pub fn new(manager: &Arc<dyn WorktreeManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for CreateWorktreePrTool {
    fn name(&self) -> &str {
        tool_names::CREATE_WORKTREE_PR
    }

    fn description(&self) -> &str {
        "为 worktree 分支调用 GitHub CLI（gh pr create）创建 Pull Request；需本机已安装并登录 gh。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "minLength": 1},
                "title": {"type": "string", "minLength": 1},
                "body": {"type": "string"},
                "base_branch": {"type": "string"}
            },
            "required": ["name", "title"],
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
            let args: CreatePrArgs = parse_arguments(arguments)?;
            if args.body.chars().count() > MAX_PR_BODY_CHARS {
                return Err(ToolError::InvalidArguments(format!(
                    "PR 正文不能超过 {MAX_PR_BODY_CHARS} 个字符"
                )));
            }
            let outcome = self
                .manager
                .create_pr(CreateWorktreePrRequest {
                    cwd: context.cwd.clone(),
                    name: args.name.trim().to_owned(),
                    title: args.title.trim().to_owned(),
                    body: args.body,
                    base_branch: args.base_branch,
                })
                .await
                .map_err(map_worktree_error)?;
            Ok(ToolOutput::success(format!(
                "已创建 Pull Request：name={} branch={} url={}",
                outcome.record.name, outcome.record.branch, outcome.url
            )))
        })
    }
}
