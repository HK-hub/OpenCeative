//! `subagent_list` 工具：列出当前会话创建的后台子代理。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use super::require_session;
use crate::harness::subagent::SubagentManager;

const EMPTY_LIST: &str = "当前会话没有后台子代理";
const LIST_HEADER: &str = "后台子代理：\n";

/// 后台子代理列表工具。
pub struct SubagentListTool {
    manager: Arc<dyn SubagentManager>,
}

impl SubagentListTool {
    /// 使用子代理管理端口创建工具。
    pub fn new(manager: Arc<dyn SubagentManager>) -> Self {
        Self { manager }
    }
}

impl Tool for SubagentListTool {
    fn name(&self) -> &str {
        tool_names::SUBAGENT_LIST
    }

    fn description(&self) -> &str {
        "列出当前会话创建的后台子代理及其状态、类型、模型调用次数与任务标签。"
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
            let parent_session_id = require_session(context)?;
            let snapshots = self.manager.list(&parent_session_id);
            if snapshots.is_empty() {
                return Ok(ToolOutput::success(EMPTY_LIST));
            }
            let mut rendered = String::from(LIST_HEADER);
            for snapshot in snapshots {
                rendered.push_str(&format!(
                    "- {} | {} | {} | model={} | source={} | model_calls={} | {}\n",
                    snapshot.session_id,
                    snapshot.status.as_str(),
                    snapshot.subagent_type,
                    snapshot.model.as_deref().unwrap_or("-"),
                    snapshot.model_source.as_deref().unwrap_or("-"),
                    snapshot.model_calls,
                    snapshot.description
                ));
            }
            Ok(ToolOutput::success(rendered))
        })
    }
}
