//! `spawn_teammate` 工具：在当前 lead 会话下创建持久队友。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{format, map_team_error, require_session, upgrade_manager};
use crate::harness::team::{
    MAX_TEAM_MEMBER_NAME_CHARS, MAX_TEAM_PROMPT_CHARS, MAX_TEAM_ROLE_CHARS, TeamManager,
    TeamSpawnRequest,
};

const EMPTY_NAME: &str = "name 不能为空";
const EMPTY_ROLE: &str = "role 不能为空";
const EMPTY_PROMPT: &str = "prompt 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct SpawnTeammateArgs {
    name: String,
    role: String,
    prompt: String,
}

/// 创建持久队友工具。
pub struct SpawnTeammateTool {
    manager: Weak<dyn TeamManager>,
}

impl SpawnTeammateTool {
    /// 以团队管理器弱引用创建工具。
    pub fn new(manager: &Arc<dyn TeamManager>) -> Self {
        Self {
            manager: Arc::downgrade(manager),
        }
    }
}

impl Tool for SpawnTeammateTool {
    fn name(&self) -> &str {
        tool_names::SPAWN_TEAMMATE
    }

    fn description(&self) -> &str {
        "在当前顶层会话（team lead）下创建一个持久队友。队友拥有独立上下文并立即开始执行 prompt；完成后自动把结果发回 lead，并保持空闲等待后续消息。队友共享当前工作目录与任务板，不能再创建队友或子代理。只在任务可拆分、需要并行或持续协作时使用；不要为一次简单查询创建团队。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_TEAM_MEMBER_NAME_CHARS,
                    "description": "团队内唯一成员名称（字母、数字、- 或 _；不能使用 lead/team-lead/*）"
                },
                "role": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_TEAM_ROLE_CHARS,
                    "description": "角色描述，例如 backend developer / tester / reviewer"
                },
                "prompt": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_TEAM_PROMPT_CHARS,
                    "description": "队友的初始自包含任务说明；队友看不到 lead 的对话历史"
                }
            },
            "required": ["name", "role", "prompt"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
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
            let lead_session_id = require_session(context)?;
            let args: SpawnTeammateArgs = parse_arguments(arguments)?;
            if args.name.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_NAME.to_owned()));
            }
            if args.role.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ROLE.to_owned()));
            }
            if args.prompt.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_PROMPT.to_owned()));
            }
            let manager = upgrade_manager(&self.manager)?;
            let member = manager
                .spawn(TeamSpawnRequest {
                    lead_session_id,
                    name: args.name,
                    role: args.role,
                    prompt: args.prompt,
                })
                .await
                .map_err(map_team_error)?;
            Ok(ToolOutput::success(format::render_spawned(&member)))
        })
    }
}
