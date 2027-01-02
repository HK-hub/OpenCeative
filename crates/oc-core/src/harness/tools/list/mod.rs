//! `list_dir` 工具：列出工作区目录内容，目录项以 `/` 结尾。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::fs::{PathKind, WorkspaceFs};
use super::support::{
    DEFAULT_DIRECTORY, TRUNCATED_SUFFIX, check_cancelled, parse_arguments, resolve_workspace_path,
};

const LIST_DIR_SUFFIX: &str = "/";

#[derive(Debug, Deserialize)]
struct ListDirArgs {
    #[serde(default)]
    path: Option<String>,
}

/// 列出目录内容工具。
pub struct ListDirTool {
    fs: Arc<dyn WorkspaceFs>,
}

impl ListDirTool {
    /// 使用给定文件系统端口创建工具。
    pub fn new(fs: Arc<dyn WorkspaceFs>) -> Self {
        Self { fs }
    }
}

impl Tool for ListDirTool {
    fn name(&self) -> &str {
        tool_names::LIST_DIR
    }

    fn description(&self) -> &str {
        "列出工作区目录内容，目录项以 / 结尾。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"path": {"type": "string", "description": "目录路径，默认工作区根目录"}},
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
            let args: ListDirArgs = parse_arguments(arguments)?;
            let raw = args.path.as_deref().unwrap_or(DEFAULT_DIRECTORY);
            let path = resolve_workspace_path(&context.cwd, &context.additional_dirs, raw)?;
            if self.fs.kind(&path)? != PathKind::Directory {
                return Err(ToolError::NotAFile(raw.to_owned()));
            }
            let mut entries: Vec<String> = self
                .fs
                .list_dir(&path)?
                .into_iter()
                .map(|entry| {
                    if entry.is_dir {
                        format!("{}{}", entry.name, LIST_DIR_SUFFIX)
                    } else {
                        entry.name
                    }
                })
                .collect();
            entries.sort();
            let limit = context.settings.max_list_entries;
            let truncated = entries.len() > limit;
            entries.truncate(limit);
            let mut content = entries.join("\n");
            if truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content,
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}
