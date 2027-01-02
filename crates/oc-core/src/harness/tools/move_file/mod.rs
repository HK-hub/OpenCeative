//! `move_file` 工具：在工作区内移动或重命名文件。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::fs::{PathKind, WorkspaceFs};
use super::support::{check_cancelled, parse_arguments, resolve_workspace_path};

#[derive(Debug, Deserialize)]
struct MoveFileArgs {
    from: String,
    to: String,
}

/// 移动或重命名文件工具。
pub struct MoveFileTool {
    fs: Arc<dyn WorkspaceFs>,
}

impl MoveFileTool {
    /// 使用给定文件系统端口创建工具。
    pub fn new(fs: Arc<dyn WorkspaceFs>) -> Self {
        Self { fs }
    }
}

impl Tool for MoveFileTool {
    fn name(&self) -> &str {
        tool_names::MOVE_FILE
    }

    fn description(&self) -> &str {
        "在工作区内移动或重命名文件。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "from": {"type": "string", "description": "源文件路径"},
                "to": {"type": "string", "description": "目标文件路径"}
            },
            "required": ["from", "to"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: MoveFileArgs = parse_arguments(arguments)?;
            let from = resolve_workspace_path(&context.cwd, &context.additional_dirs, &args.from)?;
            let to = resolve_workspace_path(&context.cwd, &context.additional_dirs, &args.to)?;
            match self.fs.kind(&from)? {
                PathKind::Missing => {
                    return Err(ToolError::Io(format!("源文件不存在：{}", args.from)));
                }
                PathKind::Directory => return Err(ToolError::NotAFile(args.from)),
                PathKind::File => {}
            }
            if self.fs.kind(&to)? != PathKind::Missing {
                return Err(ToolError::InvalidArguments(format!(
                    "目标已存在：{}",
                    args.to
                )));
            }
            if let Some(parent) = to.parent() {
                self.fs.create_dir_all(parent)?;
            }
            self.fs.rename(&from, &to)?;
            Ok(ToolOutput {
                content: format!("已移动：{} -> {}", args.from, args.to),
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}
