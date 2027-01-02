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
    #[serde(default)]
    old_string: Option<String>,
    #[serde(default)]
    new_string: Option<String>,
    #[serde(default)]
    replace_all: bool,
    #[serde(default)]
    edits: Option<Vec<EditOperation>>,
}

#[derive(Debug, Clone, Deserialize)]
struct EditOperation {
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
                "replace_all": {"type": "boolean", "description": "是否替换全部匹配，默认 false"},
                "edits": {
                    "type": "array",
                    "description": "可选多编辑列表；与 old_string/new_string 互斥，全部成功才原子写入",
                    "items": {
                        "type": "object",
                        "properties": {
                            "old_string": {"type": "string"},
                            "new_string": {"type": "string"},
                            "replace_all": {"type": "boolean"}
                        },
                        "required": ["old_string", "new_string"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["path"],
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
            let operations = normalize_operations(&args)?;
            let path = resolve_workspace_path(&context.cwd, &context.additional_dirs, &args.path)?;
            if self.fs.kind(&path)? == PathKind::Directory {
                return Err(ToolError::IsDirectory(args.path));
            }
            let bytes = self.fs.read_all(&path)?;
            let content = String::from_utf8(bytes)
                .map_err(|error| ToolError::Io(format!("文件不是合法 UTF-8：{error}")))?;
            let (updated, replaced) = apply_operations(content, &args.path, &operations)?;
            self.fs.write_atomic(&path, updated.as_bytes())?;
            Ok(ToolOutput {
                content: format!("已替换 {replaced} 处文本：{}", args.path),
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}

fn normalize_operations(args: &EditFileArgs) -> Result<Vec<EditOperation>, ToolError> {
    let has_single = args.old_string.is_some() || args.new_string.is_some();
    let has_batch = args.edits.is_some();
    if has_single == has_batch {
        return Err(ToolError::InvalidArguments(
            "必须且只能提供 edits 数组或 old_string/new_string 之一".to_owned(),
        ));
    }
    if let Some(edits) = &args.edits {
        if edits.is_empty() {
            return Err(ToolError::InvalidArguments("edits 不能为空".to_owned()));
        }
        return Ok(edits.clone());
    }
    Ok(vec![EditOperation {
        old_string: args.old_string.clone().unwrap_or_default(),
        new_string: args.new_string.clone().unwrap_or_default(),
        replace_all: args.replace_all,
    }])
}

fn apply_operations(
    mut content: String,
    path: &str,
    operations: &[EditOperation],
) -> Result<(String, usize), ToolError> {
    let mut total = 0usize;
    for (index, operation) in operations.iter().enumerate() {
        if operation.old_string.is_empty() {
            return Err(ToolError::InvalidArguments(format!(
                "第 {} 个编辑的 old_string 不能为空",
                index + 1
            )));
        }
        if operation.old_string == operation.new_string {
            return Err(ToolError::InvalidArguments(format!(
                "第 {} 个编辑的 old_string 与 new_string 相同，无需修改",
                index + 1
            )));
        }
        let active = if content.contains(&operation.old_string) {
            operation.clone()
        } else {
            adapt_line_endings(&content, operation)
        };
        let matches = content.matches(&active.old_string).count();
        if matches == 0 {
            return Err(ToolError::InvalidArguments(format!(
                "第 {} 个编辑未找到待替换文本：{path}",
                index + 1
            )));
        }
        if matches > 1 && !active.replace_all {
            return Err(ToolError::InvalidArguments(format!(
                "第 {} 个编辑待替换文本出现 {matches} 次，请提供更多上下文或设置 replace_all=true：{path}",
                index + 1
            )));
        }
        content = if active.replace_all {
            content.replace(&active.old_string, &active.new_string)
        } else {
            content.replacen(&active.old_string, &active.new_string, 1)
        };
        total = total.saturating_add(if active.replace_all { matches } else { 1 });
    }
    Ok((content, total))
}

/// 仅当精确匹配失败时，按文件当前换行风格重写编辑文本（CRLF/LF 适配）。
fn adapt_line_endings(content: &str, operation: &EditOperation) -> EditOperation {
    let content_uses_crlf = content.contains("\r\n");
    let old_uses_crlf = operation.old_string.contains("\r\n");
    let new_uses_crlf = operation.new_string.contains("\r\n");
    if content_uses_crlf && !old_uses_crlf && operation.old_string.contains('\n') {
        return EditOperation {
            old_string: to_crlf(&operation.old_string),
            new_string: if new_uses_crlf {
                operation.new_string.clone()
            } else {
                to_crlf(&operation.new_string)
            },
            replace_all: operation.replace_all,
        };
    }
    if !content_uses_crlf && (old_uses_crlf || new_uses_crlf) {
        return EditOperation {
            old_string: to_lf(&operation.old_string),
            new_string: to_lf(&operation.new_string),
            replace_all: operation.replace_all,
        };
    }
    operation.clone()
}

fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn to_lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}
