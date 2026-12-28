//! `forget` 工具：按标识删除一条长期记忆。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::harness::memory::MemoryStore;

const FORGET_DELETED: &str = "已删除记忆：";
const FORGET_NOT_FOUND: &str = "未找到该记忆：";
const WRITE_DISABLED: &str = "记忆写入已被配置关闭（memory.write_enabled=false）";

#[derive(Debug, Clone, Deserialize)]
struct ForgetArgs {
    id: String,
}

/// 长期记忆删除工具。
pub struct ForgetTool {
    store: Arc<dyn MemoryStore>,
}

impl ForgetTool {
    /// 使用记忆存储端口创建工具。
    pub fn new(store: Arc<dyn MemoryStore>) -> Self {
        Self { store }
    }
}

impl Tool for ForgetTool {
    fn name(&self) -> &str {
        tool_names::FORGET
    }

    fn description(&self) -> &str {
        "按标识删除一条长期记忆；用于纠正错误或响应用户的“忘记”请求。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"id": {"type": "string", "description": "remember 返回的记忆标识"}},
            "required": ["id"],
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
            if !context.settings.memory.write_enabled {
                return Ok(ToolOutput::error(WRITE_DISABLED));
            }
            let args: ForgetArgs = parse_arguments(arguments)?;
            let deleted = self
                .store
                .delete(args.id.trim())
                .await
                .map_err(|error| ToolError::Memory(error.to_string()))?;
            if deleted {
                Ok(ToolOutput::success(format!("{FORGET_DELETED}{}", args.id)))
            } else {
                Ok(ToolOutput::error(format!("{FORGET_NOT_FOUND}{}", args.id)))
            }
        })
    }
}
