//! `delete_file` 工具：删除工作区内的单个文件（不删除目录）。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::fs::{PathKind, WorkspaceFs};
use super::support::{check_cancelled, parse_arguments, resolve_workspace_path};

#[derive(Debug, Deserialize)]
struct PathArgs {
    path: String,
}

/// 删除文件工具。
pub struct DeleteFileTool {
    fs: Arc<dyn WorkspaceFs>,
}

impl DeleteFileTool {
    /// 使用给定文件系统端口创建工具。
    pub fn new(fs: Arc<dyn WorkspaceFs>) -> Self {
        Self { fs }
    }
}

impl Tool for DeleteFileTool {
    fn name(&self) -> &str {
        tool_names::DELETE_FILE
    }

    fn description(&self) -> &str {
        "删除工作区内的单个文件，不删除目录。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"path": {"type": "string", "description": "目标文件路径"}},
            "required": ["path"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::High
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
            network: false,
            process: true,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: PathArgs = parse_arguments(arguments)?;
            let path = resolve_workspace_path(&context.cwd, &context.additional_dirs, &args.path)?;
            match self.fs.kind(&path)? {
                PathKind::Missing => {
                    return Err(ToolError::Io(format!("文件不存在：{}", args.path)));
                }
                PathKind::Directory => return Err(ToolError::IsDirectory(args.path)),
                PathKind::File => self.fs.remove_file(&path)?,
            }
            Ok(ToolOutput {
                content: format!("已删除文件：{}", args.path),
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}
