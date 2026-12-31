//! `read_file` 工具：读取工作区内文本文件，超限截断并标记。

use std::path::Path;
use std::sync::Arc;

use base64::Engine as _;
use oc_protocol::{ApprovalRisk, MessageAttachment, MessageAttachmentKind, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::fs::{PathKind, WorkspaceFs};
use super::support::{TRUNCATED_SUFFIX, check_cancelled, parse_arguments, resolve_workspace_path};

const DEFAULT_START_LINE: u64 = 1;
const MAX_READ_LINE_SPAN: u64 = 2_000;
const LINE_NUMBER_SEPARATOR: &str = "\t";
const BINARY_SNIFF_BYTES: usize = 8_192;

#[derive(Debug, Deserialize)]
struct ReadFileArgs {
    path: String,
    #[serde(default)]
    start_line: Option<u64>,
    #[serde(default)]
    end_line: Option<u64>,
    #[serde(default)]
    line_numbers: Option<bool>,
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
                "path": {"type": "string", "description": "相对或工作区内绝对路径"},
                "start_line": {"type": "integer", "minimum": 1, "description": "可选起始行号（从 1 开始）"},
                "end_line": {"type": "integer", "minimum": 1, "description": "可选结束行号（包含）"},
                "line_numbers": {"type": "boolean", "description": "是否输出行号，默认 false"}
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
            if let Some((mime_type, kind, label)) = media_kind(&path) {
                return read_media(
                    args,
                    MediaContent {
                        path,
                        bytes,
                        truncated,
                        mime_type,
                        kind,
                        label,
                    },
                );
            }
            if bytes.iter().take(BINARY_SNIFF_BYTES).any(|byte| *byte == 0) {
                return Err(ToolError::BinaryFile(args.path));
            }
            let mut content = String::from_utf8_lossy(&bytes).into_owned();
            if truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            if args.start_line.is_some()
                || args.end_line.is_some()
                || args.line_numbers.unwrap_or(false)
            {
                let numbered = args
                    .line_numbers
                    .unwrap_or(args.start_line.is_some() || args.end_line.is_some());
                content = format_lines(&content, args.start_line, args.end_line, numbered)?;
            }
            Ok(ToolOutput {
                content,
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}

fn media_kind(path: &Path) -> Option<(&'static str, MessageAttachmentKind, &'static str)> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "png" => Some(("image/png", MessageAttachmentKind::Image, "图片")),
        "jpg" | "jpeg" => Some(("image/jpeg", MessageAttachmentKind::Image, "图片")),
        "gif" => Some(("image/gif", MessageAttachmentKind::Image, "图片")),
        "webp" => Some(("image/webp", MessageAttachmentKind::Image, "图片")),
        "pdf" => Some(("application/pdf", MessageAttachmentKind::File, "PDF")),
        _ => None,
    }
}

struct MediaContent<'a> {
    path: std::path::PathBuf,
    bytes: Vec<u8>,
    truncated: bool,
    mime_type: &'a str,
    kind: MessageAttachmentKind,
    label: &'a str,
}

fn read_media(args: ReadFileArgs, media: MediaContent<'_>) -> Result<ToolOutput, ToolError> {
    let MediaContent {
        path,
        bytes,
        truncated,
        mime_type,
        kind,
        label,
    } = media;
    if args.start_line.is_some() || args.end_line.is_some() || args.line_numbers.unwrap_or(false) {
        return Err(ToolError::InvalidArguments(format!(
            "{label} 文件不支持按行读取"
        )));
    }
    if truncated {
        return Ok(ToolOutput::error(format!(
            "{label} 文件超过 max_file_read_bytes 上限，未附加多模态内容：{}",
            args.path
        )));
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned);
    let attachment = MessageAttachment {
        kind,
        name,
        mime_type: mime_type.to_owned(),
        data_base64: Some(encoded),
        url: None,
    };
    let content = format!(
        "已读取{label}：{}（{mime_type}，{} 字节），内容见附件。",
        args.path,
        bytes.len()
    );
    Ok(ToolOutput::success(content).with_attachments(vec![attachment]))
}

fn format_lines(
    content: &str,
    start_line: Option<u64>,
    end_line: Option<u64>,
    numbered: bool,
) -> Result<String, ToolError> {
    let lines: Vec<&str> = content.lines().collect();
    let total = u64::try_from(lines.len()).unwrap_or(u64::MAX);
    let start = start_line.unwrap_or(DEFAULT_START_LINE);
    if start == 0 {
        return Err(ToolError::InvalidArguments(
            "start_line 必须大于等于 1".to_owned(),
        ));
    }
    let end = match end_line {
        Some(end) if end < start => {
            return Err(ToolError::InvalidArguments(
                "end_line 必须大于等于 start_line".to_owned(),
            ));
        }
        Some(end) => end.min(total),
        None => total,
    };
    if end.saturating_sub(start).saturating_add(1) > MAX_READ_LINE_SPAN {
        return Err(ToolError::InvalidArguments(format!(
            "单次读取行数不能超过 {MAX_READ_LINE_SPAN}"
        )));
    }
    if start > total || total == 0 {
        return Ok(String::new());
    }
    let start_index = usize::try_from(start - 1).unwrap_or(usize::MAX);
    let end_index = usize::try_from(end).unwrap_or(lines.len()).min(lines.len());
    let selected = &lines[start_index..end_index];
    if !numbered {
        return Ok(selected.join("\n"));
    }
    let mut output = String::new();
    for (offset, line) in selected.iter().enumerate() {
        let line_number = start.saturating_add(u64::try_from(offset).unwrap_or(0));
        output.push_str(&format!("{line_number:>6}{LINE_NUMBER_SEPARATOR}{line}"));
        if offset + 1 < selected.len() {
            output.push('\n');
        }
    }
    Ok(output)
}
