//! `write_file` 工具：在工作区内创建或覆盖文件。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::fs::{PathKind, WorkspaceFs};
use super::support::{check_cancelled, parse_arguments, resolve_workspace_path};

#[derive(Debug, Deserialize)]
struct WriteFileArgs {
    path: String,
    content: String,
}

/// 写入工作区文件工具。
pub struct WriteFileTool {
    fs: Arc<dyn WorkspaceFs>,
}

impl WriteFileTool {
    /// 使用给定文件系统端口创建工具。
    pub fn new(fs: Arc<dyn WorkspaceFs>) -> Self {
        Self { fs }
    }
}

impl Tool for WriteFileTool {
    fn name(&self) -> &str {
        tool_names::WRITE_FILE
    }

    fn description(&self) -> &str {
        "在工作区内创建或覆盖文件。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "目标文件路径"},
                "content": {"type": "string", "description": "完整文件内容"}
            },
            "required": ["path", "content"],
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
            let args: WriteFileArgs = parse_arguments(arguments)?;
            let path = resolve_workspace_path(&context.cwd, &context.additional_dirs, &args.path)?;
            let kind = self.fs.kind(&path)?;
            if kind == PathKind::Directory {
                return Err(ToolError::IsDirectory(args.path));
            }
            let bytes = args.content.as_bytes();
            self.fs.write_atomic(&path, bytes)?;
            let action = if kind == PathKind::File {
                "覆盖已有文件"
            } else {
                "新建文件"
            };
            Ok(ToolOutput {
                content: format!("已写入 {} 字节：{}（{action}）", bytes.len(), args.path),
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}
