//! `edit_file` 工具：按精确文本替换修改文件；多处命中且未开启 `replace_all` 时拒绝执行。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::fs::{PathKind, WorkspaceFs};
use super::support::{check_cancelled, parse_arguments, resolve_workspace_path};

#[derive(Debug, Deserialize)]
struct EditFileArgs {
    path: String,
    old_string: String,
    new_string: String,
    #[serde(default)]
    replace_all: bool,
}

/// 精确文本替换编辑工具。
pub struct EditFileTool {
    fs: Arc<dyn WorkspaceFs>,
}

impl EditFileTool {
    /// 使用给定文件系统端口创建工具。
    pub fn new(fs: Arc<dyn WorkspaceFs>) -> Self {
        Self { fs }
    }
}

impl Tool for EditFileTool {
    fn name(&self) -> &str {
        tool_names::EDIT_FILE
    }

    fn description(&self) -> &str {
        "在工作区内按精确文本替换修改现有文件；多处命中且未开启 replace_all 时拒绝执行。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "目标文件路径"},
                "old_string": {"type": "string", "description": "要替换的精确文本"},
                "new_string": {"type": "string", "description": "替换后的文本"},
                "replace_all": {"type": "boolean", "description": "是否替换全部匹配，默认 false"}
            },
            "required": ["path", "old_string", "new_string"],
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
            let args: EditFileArgs = parse_arguments(arguments)?;
            if args.old_string.is_empty() {
                return Err(ToolError::InvalidArguments(
                    "old_string 不能为空".to_owned(),
                ));
            }
            let path = resolve_workspace_path(&context.cwd, &args.path)?;
            if self.fs.kind(&path)? == PathKind::Directory {
                return Err(ToolError::IsDirectory(args.path));
            }
            let bytes = self.fs.read_all(&path)?;
            let content = String::from_utf8(bytes)
                .map_err(|error| ToolError::Io(format!("文件不是合法 UTF-8：{error}")))?;
            let matches = content.matches(&args.old_string).count();
            if matches == 0 {
                return Err(ToolError::InvalidArguments(format!(
                    "文件中未找到待替换文本：{}",
                    args.path
                )));
            }
            if matches > 1 && !args.replace_all {
                return Err(ToolError::InvalidArguments(format!(
                    "待替换文本在文件中出现 {matches} 次，请提供更多上下文或设置 replace_all=true：{}",
                    args.path
                )));
            }
            let updated = if args.replace_all {
                content.replace(&args.old_string, &args.new_string)
            } else {
                content.replacen(&args.old_string, &args.new_string, 1)
            };
            self.fs.write(&path, updated.as_bytes())?;
            let replaced = if args.replace_all { matches } else { 1 };
            Ok(ToolOutput {
                content: format!("已替换 {replaced} 处文本：{}", args.path),
                is_error: false,
            })
        })
    }
}
