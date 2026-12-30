//! `subagent_wait` 工具：有界等待后台子代理结束并取回结果。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use super::{map_subagent_error, require_session, wait_for_cancel};
use crate::harness::subagent::{
    MAX_SUBAGENT_MAX_WAIT_MS, SubagentManager, SubagentSnapshot, SubagentStatus,
};

const WAIT_LIMIT_PREFIX: &str = "wait_ms 不能超过配置上限（毫秒）：";
const EMPTY_LIST: &str = "当前会话没有后台子代理";
const RUNNING_NOTICE: &str = "（仍在运行，可稍后再次调用 subagent_wait）";
const CANCELLED_NOTICE: &str = "（已取消）";
const FAILED_PREFIX: &str = "错误：";

#[derive(Debug, Clone, Deserialize)]
struct SubagentWaitArgs {
    #[serde(default)]
    session_ids: Vec<String>,
    #[serde(default)]
    wait_ms: u64,
}

/// 后台子代理等待工具。
pub struct SubagentWaitTool {
    manager: Arc<dyn SubagentManager>,
}

impl SubagentWaitTool {
    /// 使用子代理管理端口创建工具。
    pub fn new(manager: Arc<dyn SubagentManager>) -> Self {
        Self { manager }
    }
}

impl Tool for SubagentWaitTool {
    fn name(&self) -> &str {
        tool_names::SUBAGENT_WAIT
    }

    fn description(&self) -> &str {
        "等待后台子代理进入终态并取回结果。session_ids 省略时等待当前会话全部后台子代理；wait_ms=0 或省略立即返回当前快照；仅在确实需要等待时传入 wait_ms，不要忙等轮询。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "session_ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "要等待的后台子代理 session_id 列表；省略表示当前会话全部后台子代理"
                },
                "wait_ms": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": MAX_SUBAGENT_MAX_WAIT_MS,
                    "description": "最长等待毫秒数；0 或省略立即返回快照"
                }
            },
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
            let parent_session_id = require_session(context)?;
            let args: SubagentWaitArgs = parse_arguments(arguments)?;
            let max_wait_ms = context.settings.subagent.max_wait_ms;
            if args.wait_ms > max_wait_ms {
                return Err(ToolError::InvalidArguments(format!(
                    "{WAIT_LIMIT_PREFIX}{max_wait_ms}"
                )));
            }
            let mut cancel = context.cancel.clone();
            let snapshots = tokio::select! {
                result = self
                    .manager
                    .wait(&parent_session_id, &args.session_ids, args.wait_ms) => {
                    result.map_err(map_subagent_error)?
                }
                _ = wait_for_cancel(&mut cancel) => return Err(ToolError::Cancelled),
            };
            if snapshots.is_empty() {
                return Ok(ToolOutput::success(EMPTY_LIST));
            }
            Ok(ToolOutput::success(render_snapshots(&snapshots)))
        })
    }
}

fn render_snapshots(snapshots: &[SubagentSnapshot]) -> String {
    let mut rendered = format!("后台子代理结果（{} 个）：", snapshots.len());
    for snapshot in snapshots {
        rendered.push_str(&format!(
            "\n--- session_id={} status={} type={} model={} source={} model_calls={} description={} ---\n",
            snapshot.session_id,
            snapshot.status.as_str(),
            snapshot.subagent_type,
            snapshot.model.as_deref().unwrap_or("-"),
            snapshot.model_source.as_deref().unwrap_or("-"),
            snapshot.model_calls,
            snapshot.description
        ));
        rendered.push_str(&render_body(snapshot));
    }
    rendered
}

fn render_body(snapshot: &SubagentSnapshot) -> String {
    match snapshot.status {
        SubagentStatus::Succeeded => snapshot.final_response.clone().unwrap_or_default(),
        SubagentStatus::Failed => format!(
            "{FAILED_PREFIX}{}",
            snapshot.error.as_deref().unwrap_or("子代理执行失败")
        ),
        SubagentStatus::Cancelled => CANCELLED_NOTICE.to_owned(),
        SubagentStatus::Running => RUNNING_NOTICE.to_owned(),
    }
}
