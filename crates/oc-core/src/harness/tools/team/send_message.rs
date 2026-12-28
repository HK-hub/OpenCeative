//! `send_message` 工具：向团队成员或 lead 发送邮箱消息。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{format, map_team_error, require_session, upgrade_manager};
use crate::harness::team::{MAX_TEAM_MAX_MESSAGE_CHARS, TeamManager, TeamSendRequest};

const EMPTY_TO: &str = "to 不能为空";
const EMPTY_CONTENT: &str = "content 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct SendMessageArgs {
    to: String,
    content: String,
}

/// 团队消息发送工具。
pub struct SendMessageTool {
    manager: Weak<dyn TeamManager>,
}

impl SendMessageTool {
    /// 以团队管理器弱引用创建工具。
    pub fn new(manager: &Arc<dyn TeamManager>) -> Self {
        Self {
            manager: Arc::downgrade(manager),
        }
    }
}

impl Tool for SendMessageTool {
    fn name(&self) -> &str {
        tool_names::SEND_MESSAGE
    }

    fn description(&self) -> &str {
        "向团队成员发送消息。to 可以是成员名、lead 或 *（广播，代价随成员数线性增长，慎用）。消息写入 SQLite 邮箱：空闲队友会被唤醒并继续工作；lead 忙碌时消息会等到其当前 turn 结束后再自动注入。普通文本回复不会自动发给其他成员，需要沟通时必须调用本工具。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "to": {
                    "type": "string",
                    "minLength": 1,
                    "description": "收件人：成员名、lead（或 team-lead）或 * 广播"
                },
                "content": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_TEAM_MAX_MESSAGE_CHARS,
                    "description": "要发送的消息正文"
                }
            },
            "required": ["to", "content"],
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
            let sender_session_id = require_session(context)?;
            let args: SendMessageArgs = parse_arguments(arguments)?;
            if args.to.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_TO.to_owned()));
            }
            if args.content.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_CONTENT.to_owned()));
            }
            let manager = upgrade_manager(&self.manager)?;
            let receipt = manager
                .send_message(TeamSendRequest {
                    sender_session_id,
                    to: args.to,
                    content: args.content,
                })
                .await
                .map_err(map_team_error)?;
            Ok(ToolOutput::success(format::render_send_receipt(&receipt)))
        })
    }
}
