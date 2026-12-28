//! `subagent_kill` 工具：终止运行中的后台子代理。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::require_session;
use crate::harness::subagent::SubagentManager;

const EMPTY_ID: &str = "session_id 不能为空";
const KILLED_PREFIX: &str = "已请求终止后台子代理：session_id=";
const NOT_KILLABLE_PREFIX: &str = "后台子代理不存在、已结束或正在终止：";

#[derive(Debug, Clone, Deserialize)]
struct SubagentKillArgs {
    session_id: String,
}

/// 后台子代理终止工具。
pub struct SubagentKillTool {
    manager: Arc<dyn SubagentManager>,
}

impl SubagentKillTool {
    /// 使用子代理管理端口创建工具。
    pub fn new(manager: Arc<dyn SubagentManager>) -> Self {
        Self { manager }
    }
}

impl Tool for SubagentKillTool {
    fn name(&self) -> &str {
        tool_names::SUBAGENT_KILL
    }

    fn description(&self) -> &str {
        "终止当前会话创建的一个运行中的后台子代理（发送取消信号）。已结束或正在终止的子代理返回错误提示。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "session_id": {"type": "string", "description": "要终止的后台子代理 session_id"}
            },
            "required": ["session_id"],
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
            let parent_session_id = require_session(context)?;
            let args: SubagentKillArgs = parse_arguments(arguments)?;
            if args.session_id.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
            }
            if self.manager.kill(&parent_session_id, &args.session_id) {
                Ok(ToolOutput::success(format!(
                    "{KILLED_PREFIX}{}",
                    args.session_id
                )))
            } else {
                Ok(ToolOutput::error(format!(
                    "{NOT_KILLABLE_PREFIX}{}",
                    args.session_id
                )))
            }
        })
    }
}
