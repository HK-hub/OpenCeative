//! `background_list` 工具：列出当前会话的后台任务。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use crate::harness::background::BackgroundTaskManager;

const NO_SESSION: &str = "后台任务需要会话上下文";
const EMPTY_LIST: &str = "当前会话没有后台任务";
const LIST_HEADER: &str = "会话后台任务：\n";
const NO_EXIT_CODE: &str = "-";

/// 后台任务列表工具。
pub struct BackgroundListTool {
    manager: Arc<dyn BackgroundTaskManager>,
}

impl BackgroundListTool {
    /// 使用后台任务管理端口创建工具。
    pub fn new(manager: Arc<dyn BackgroundTaskManager>) -> Self {
        Self { manager }
    }
}

impl Tool for BackgroundListTool {
    fn name(&self) -> &str {
        tool_names::BACKGROUND_LIST
    }

    fn description(&self) -> &str {
        "列出当前会话的后台任务及其状态、退出码与命令行。"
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
                .manager
                .list(&session_id)
                .await
                .map_err(|error| ToolError::Background(error.to_string()))?;
            if tasks.is_empty() {
                return Ok(ToolOutput::success(EMPTY_LIST));
            }
            let mut rendered = String::from(LIST_HEADER);
            for task in tasks {
                let exit_code = task
                    .exit_code
                    .map_or_else(|| NO_EXIT_CODE.to_owned(), |code| code.to_string());
                rendered.push_str(&format!(
                    "- {} | {} | exit={} | {}\n",
                    task.id,
                    task.status.as_str(),
                    exit_code,
                    task.command
                ));
            }
            Ok(ToolOutput::success(rendered))
        })
    }
}
