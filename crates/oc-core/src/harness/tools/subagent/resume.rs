//! `subagent_resume` 工具：续聊已有子代理会话并返回结果/会话标识。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{
    BACKGROUND_GUIDE, BACKGROUND_PREFIX, COMPLETED_PREFIX, map_subagent_error, require_session,
};
use crate::harness::subagent::{
    MAX_SUBAGENT_DESCRIPTION_CHARS, MAX_SUBAGENT_MODEL_CHARS, SubagentLaunch, SubagentManager,
    SubagentResumeRequest,
};

#[derive(Debug, Clone, Deserialize)]
struct ResumeArgs {
    session_id: String,
    prompt: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    run_in_background: bool,
    #[serde(default)]
    model: Option<String>,
}

/// 子代理续聊工具。
pub struct SubagentResumeTool {
    manager: Arc<dyn SubagentManager>,
    schema: Value,
}

impl SubagentResumeTool {
    /// 基于子代理管理器创建续聊工具。
    pub fn new(manager: Arc<dyn SubagentManager>) -> Self {
        let schema = json!({
            "type": "object",
            "properties": {
                "session_id": {
                    "type": "string",
                    "minLength": 1,
                    "description": "要续聊的子代理会话标识（来自 subagent/subagent_list 返回的 session_id）"
                },
                "prompt": {
                    "type": "string",
                    "minLength": 1,
                    "description": "追加给该子代理的新任务说明；子代理保留之前的对话历史"
                },
                "description": {
                    "type": "string",
                    "maxLength": MAX_SUBAGENT_DESCRIPTION_CHARS,
                    "description": "可选的新任务标签，用于展示"
                },
                "run_in_background": {
                    "type": "boolean",
                    "description": "true 立即返回并后台续跑，完成后自动通知父会话；默认 false 同步等待"
                },
                "model": {
                    "type": "string",
                    "maxLength": MAX_SUBAGENT_MODEL_CHARS,
                    "description": "可选模型覆盖；省略时沿用 profile 或父会话当前模型"
                }
            },
            "required": ["session_id", "prompt"],
            "additionalProperties": false
        });
        Self { manager, schema }
    }
}

impl Tool for SubagentResumeTool {
    fn name(&self) -> &str {
        tool_names::SUBAGENT_RESUME
    }

    fn description(&self) -> &str {
        "续聊一个已存在的子代理会话：复用其历史消息与子代理类型元数据，追加新任务。适用于继续未完成的子任务、追问结论或补充范围；仅可续聊当前父会话创建的子代理。同步/后台语义与 subagent 工具一致。"
    }

    fn parameters_schema(&self) -> Value {
        self.schema.clone()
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
            let parent_session_id = require_session(context)?;
            let args: ResumeArgs = parse_arguments(arguments)?;
            let request = SubagentResumeRequest {
                parent_session_id,
                session_id: args.session_id,
                prompt: args.prompt,
                description: args.description,
                run_in_background: args.run_in_background,
                model: args.model,
                parent_policy: context.current_model_policy.clone(),
            };
            let launch = self
                .manager
                .resume(request, context.cancel.clone())
                .await
                .map_err(map_subagent_error)?;
            Ok(match launch {
                SubagentLaunch::Completed(outcome) => ToolOutput::success(format!(
                    "{COMPLETED_PREFIX}session_id={} type={} model_calls={}\n{}",
                    outcome.session_id,
                    outcome.subagent_type,
                    outcome.model_calls,
                    outcome.final_response
                )),
                SubagentLaunch::Started(snapshot) => ToolOutput::success(format!(
                    "{BACKGROUND_PREFIX}session_id={} type={} description={}{BACKGROUND_GUIDE}",
                    snapshot.session_id, snapshot.subagent_type, snapshot.description
                )),
            })
        })
    }
}
