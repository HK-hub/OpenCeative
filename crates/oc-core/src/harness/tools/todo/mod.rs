//! `todo_write` 工具：维护当前会话的任务清单。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, TodoItem, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::domain::repositories::SessionTodoRepository;
use crate::harness::todo::{DEFAULT_TODO_MAX_ACTIVE_FORM_CHARS, TodoSettings};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments};

const TODO_WRITE_HEADER: &str = "已更新待办事项：\n";

#[derive(Debug, Clone, Deserialize)]
struct TodoArgs {
    items: Vec<TodoItem>,
}

/// 任务清单维护工具。
pub struct TodoWriteTool {
    todos: Arc<dyn SessionTodoRepository>,
}

impl TodoWriteTool {
    /// 注入会话待办仓储。
    pub fn new(todos: Arc<dyn SessionTodoRepository>) -> Self {
        Self { todos }
    }
}

impl Tool for TodoWriteTool {
    fn name(&self) -> &str {
        tool_names::TODO_WRITE
    }

    fn description(&self) -> &str {
        "整体更新当前会话的待办清单；应包含全部未完成与已完成事项。进行中的事项建议提供 active_form（进行时描述，如“正在运行测试”）。"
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
                            "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]},
                            "active_form": {"type": "string", "maxLength": DEFAULT_TODO_MAX_ACTIVE_FORM_CHARS, "description": "进行时描述（可选，用于 in_progress 事项）"}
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
            validate_items(&args.items, context.settings.todo)?;
            let session_id = context.session_id.as_deref().ok_or_else(|| {
                ToolError::InvalidArguments("todo_write 需要会话上下文".to_owned())
            })?;
            self.todos
                .replace(session_id, args.items.clone())
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            let items: Vec<Value> = args
                .items
                .iter()
                .map(|item| {
                    let mut value =
                        json!({"content": item.content, "status": item.status.as_str()});
                    if let Some(active_form) = &item.active_form {
                        value["active_form"] = json!(active_form);
                    }
                    value
                })
                .collect();
            let pretty = serde_json::to_string_pretty(&items)
                .map_err(|error| ToolError::Io(error.to_string()))?;
            Ok(ToolOutput {
                content: format!("{TODO_WRITE_HEADER}{pretty}"),
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}

fn validate_items(items: &[TodoItem], settings: TodoSettings) -> Result<(), ToolError> {
    if items.len() > settings.max_items {
        return Err(ToolError::InvalidArguments(format!(
            "待办事项不能超过 {} 条",
            settings.max_items
        )));
    }
    for item in items {
        let content = item.content.trim();
        if content.is_empty() {
            return Err(ToolError::InvalidArguments(
                "待办事项内容不能为空".to_owned(),
            ));
        }
        if content.chars().count() > settings.max_content_chars {
            return Err(ToolError::InvalidArguments(format!(
                "单条待办内容不能超过 {} 个字符",
                settings.max_content_chars
            )));
        }
        if let Some(active_form) = &item.active_form {
            let trimmed = active_form.trim();
            if trimmed.is_empty() || trimmed.chars().count() > settings.max_active_form_chars {
                return Err(ToolError::InvalidArguments(format!(
                    "单条待办 active_form 必须为 1..={} 个字符",
                    settings.max_active_form_chars
                )));
            }
        }
    }
    Ok(())
}
