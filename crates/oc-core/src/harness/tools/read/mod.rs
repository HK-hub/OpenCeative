//! `read_file` 工具：读取工作区内文本文件，超限截断并标记。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::fs::{PathKind, WorkspaceFs};
use super::support::{TRUNCATED_SUFFIX, check_cancelled, parse_arguments, resolve_workspace_path};

#[derive(Debug, Deserialize)]
struct ReadFileArgs {
    path: String,
}

/// 读取工作区文件工具。
pub struct ReadFileTool {
    fs: Arc<dyn WorkspaceFs>,
}

impl ReadFileTool {
    /// 使用给定文件系统端口创建工具。
    pub fn new(fs: Arc<dyn WorkspaceFs>) -> Self {
        Self { fs }
    }
}

impl Tool for ReadFileTool {
    fn name(&self) -> &str {
        tool_names::READ_FILE
    }

    fn description(&self) -> &str {
        "读取工作区内的文本文件；超出大小上限时截断并标记。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "相对或工作区内绝对路径"}
            },
            "required": ["path"],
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
            let args: ReadFileArgs = parse_arguments(arguments)?;
            let path = resolve_workspace_path(&context.cwd, &args.path)?;
            if self.fs.kind(&path)? == PathKind::Directory {
                return Err(ToolError::IsDirectory(args.path));
            }
            let (bytes, truncated) = self
                .fs
                .read_limited(&path, context.settings.max_file_read_bytes)?;
            let mut content = String::from_utf8_lossy(&bytes).into_owned();
            if truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content,
                is_error: false,
            })
        })
    }
}
