//! `todo_write` 工具：维护当前会话的任务清单。

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments};

const TODO_WRITE_HEADER: &str = "已更新待办事项：\n";

#[derive(Debug, Clone, Deserialize)]
struct TodoArgs {
    items: Vec<TodoItem>,
}

#[derive(Debug, Clone, Deserialize)]
struct TodoItem {
    content: String,
    #[serde(default)]
    status: TodoStatus,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TodoStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
}

impl TodoStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
        }
    }
}

/// 任务清单维护工具。
pub struct TodoWriteTool;

impl Tool for TodoWriteTool {
    fn name(&self) -> &str {
        tool_names::TODO_WRITE
    }

    fn description(&self) -> &str {
        "维护当前会话的任务清单。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": {"type": "string"},
                            "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]}
                        },
                        "required": ["content"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["items"],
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
            let args: TodoArgs = parse_arguments(arguments)?;
            if args.items.iter().any(|item| item.content.trim().is_empty()) {
                return Err(ToolError::InvalidArguments(
                    "待办事项内容不能为空".to_owned(),
                ));
            }
            let items: Vec<Value> = args
                .items
                .iter()
                .map(|item| json!({"content": item.content, "status": item.status.as_str()}))
                .collect();
            let pretty = serde_json::to_string_pretty(&items)
                .map_err(|error| ToolError::Io(error.to_string()))?;
            Ok(ToolOutput {
                content: format!("{TODO_WRITE_HEADER}{pretty}"),
                is_error: false,
            })
        })
    }
}
