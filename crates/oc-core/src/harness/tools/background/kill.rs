//! `background_kill` 工具：终止后台任务。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use crate::harness::background::BackgroundTaskManager;

const EMPTY_ID: &str = "id 不能为空";
const KILLED_PREFIX: &str = "已请求终止后台任务：";
const NOT_KILLABLE_PREFIX: &str = "后台任务不存在、已结束或正在终止：";

#[derive(Debug, Clone, Deserialize)]
struct BackgroundKillArgs {
    id: String,
}

/// 后台任务终止工具。
pub struct BackgroundKillTool {
    manager: Arc<dyn BackgroundTaskManager>,
}

impl BackgroundKillTool {
    /// 使用后台任务管理端口创建工具。
    pub fn new(manager: Arc<dyn BackgroundTaskManager>) -> Self {
        Self { manager }
    }
}

impl Tool for BackgroundKillTool {
    fn name(&self) -> &str {
        tool_names::BACKGROUND_KILL
    }

    fn description(&self) -> &str {
        "终止一个仍在运行的后台任务（发送终止信号）。已结束或正在终止的任务返回错误提示。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "要终止的后台任务 id"}
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
            network: false,
            process: false,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: BackgroundKillArgs = parse_arguments(arguments)?;
            if args.id.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
            }
            if self.manager.kill(&args.id) {
                Ok(ToolOutput::success(format!("{KILLED_PREFIX}{}", args.id)))
            } else {
                Ok(ToolOutput::error(format!(
                    "{NOT_KILLABLE_PREFIX}{}",
                    args.id
                )))
            }
        })
    }
}
