//! `@file` 材料化：工作区安全路径、文本内联、目录清单与图片/PDF 附件。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use oc_protocol::{MessageAttachment, MessageAttachmentKind};

use crate::harness::prompt_input::constants::{BINARY_SNIFF_BYTES, MAX_LINE_RANGE_SPAN};
use crate::harness::prompt_input::error::PromptInputError;
use crate::harness::prompt_input::parse::{FileMention, LineRange};
use crate::harness::prompt_input::settings::PromptInputSettings;
use crate::harness::tools::support::{MediaKind, detect_media_kind, resolve_workspace_path};
use crate::harness::tools::{PathKind, WorkspaceFs};

use super::render::escape_attribute;

const TRUNCATED_MARKER: &str = "\n[内容已按 prompt_input 上限截断]";
const OMITTED_ENTRIES_PREFIX: &str = "\n...（已省略 ";
const OMITTED_ENTRIES_SUFFIX: &str = " 项）";

/// 解析并材料化全部 `@file` 提及。
pub(crate) fn resolve_files(
    fs: &dyn WorkspaceFs,
    mentions: &[FileMention],
    cwd: &Path,
    additional_dirs: &[PathBuf],
    settings: PromptInputSettings,
    existing_attachments: usize,
) -> Result<(Vec<String>, Vec<MessageAttachment>), PromptInputError> {
    let unique = unique_mentions(mentions);
    if unique.len() > settings.max_file_mentions {
        return Err(PromptInputError::TooManyFiles(settings.max_file_mentions));
    }
    let mut blocks = Vec::new();
    let mut attachments = Vec::new();
    let mut attachment_count = existing_attachments;
    let mut inline_bytes = 0;
    for mention in &unique {
        let resolved =
            resolve_workspace_path(cwd, additional_dirs, &mention.path).map_err(map_tool_error)?;
        match fs.kind(&resolved).map_err(map_tool_error)? {
            PathKind::Missing => {
                return Err(PromptInputError::FileNotFound(mention.path.clone()));
            }
            PathKind::Directory => {
                if mention.line_range.is_some() {
                    return Err(PromptInputError::InvalidLineRange {
                        path: mention.path.clone(),
                        reason: "目录引用不支持行范围".to_owned(),
                    });
                }
                let block = directory_block(fs, &resolved, mention, settings, &mut inline_bytes)?;
                blocks.push(block);
            }
            PathKind::File => {
                let (block, attachment) = file_block(
                    fs,
                    &resolved,
                    mention,
                    settings,
                    &mut attachment_count,
                    &mut inline_bytes,
                )?;
                blocks.push(block);
                if let Some(attachment) = attachment {
                    attachments.push(attachment);
                }
            }
        }
    }
    Ok((blocks, attachments))
}

fn file_block(
    fs: &dyn WorkspaceFs,
    path: &Path,
    mention: &FileMention,
    settings: PromptInputSettings,
    attachment_count: &mut usize,
    inline_bytes: &mut usize,
) -> Result<(String, Option<MessageAttachment>), PromptInputError> {
    if let Some(media) = detect_media_kind(path) {
        return media_file_block(fs, path, mention, media, settings, attachment_count);
    }
    text_file_block(fs, path, mention, settings, inline_bytes)
}

fn media_file_block(
    fs: &dyn WorkspaceFs,
    path: &Path,
    mention: &FileMention,
    media: MediaKind,
    settings: PromptInputSettings,
    attachment_count: &mut usize,
) -> Result<(String, Option<MessageAttachment>), PromptInputError> {
    if let Some(range) = mention.line_range {
        return Err(PromptInputError::InvalidLineRange {
            path: mention.path.clone(),
            reason: format!("媒体文件不支持行范围 #L{}", range.start),
        });
    }
    if *attachment_count >= settings.max_attachments {
        return Err(PromptInputError::TooManyAttachments(
            settings.max_attachments,
        ));
    }
    let (bytes, truncated) = fs
        .read_limited(path, settings.max_attachment_bytes)
        .map_err(map_tool_error)?;
    if truncated {
        return Err(PromptInputError::FileTooLarge {
            path: mention.path.clone(),
            max: settings.max_attachment_bytes,
        });
    }
    if bytes.is_empty() {
        return Err(PromptInputError::FileEmpty(mention.path.clone()));
    }
    *attachment_count += 1;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned);
    let attachment = MessageAttachment {
        kind: media.attachment_kind,
        name: name.clone(),
        mime_type: media.mime_type.to_owned(),
        data_base64: Some(encoded),
        url: None,
    };
    let block = render_media_block(mention, media, name.as_deref());
    Ok((block, Some(attachment)))
}

fn render_media_block(mention: &FileMention, media: MediaKind, name: Option<&str>) -> String {
    let kind_label = match media.attachment_kind {
        MessageAttachmentKind::Image => "image",
        MessageAttachmentKind::File => "file",
    };
    format!(
        "<file path=\"{}\" mime=\"{}\" attachment=\"{}\">已附加为多模态附件：{}</file>",
        escape_attribute(&mention.path),
        media.mime_type,
        kind_label,
        escape_attribute(name.unwrap_or(&mention.path))
    )
}

fn text_file_block(
    fs: &dyn WorkspaceFs,
    path: &Path,
    mention: &FileMention,
    settings: PromptInputSettings,
    inline_bytes: &mut usize,
) -> Result<(String, Option<MessageAttachment>), PromptInputError> {
    let (bytes, truncated) = fs
        .read_limited(path, settings.max_file_bytes)
        .map_err(map_tool_error)?;
    if bytes.iter().take(BINARY_SNIFF_BYTES).any(|byte| *byte == 0) {
        return Err(PromptInputError::FileBinary(mention.path.clone()));
    }
    let content = if truncated {
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        String::from_utf8(bytes).map_err(|_| PromptInputError::FileNotUtf8(mention.path.clone()))?
    };
    let (mut body, line_label) = match mention.line_range {
        Some(range) => {
            let (selected, label) = select_lines(&content, range, &mention.path)?;
            (selected, Some(label))
        }
        None => (content, None),
    };
    if truncated {
        body.push_str(TRUNCATED_MARKER);
    }
    add_inline_bytes(inline_bytes, body.len(), settings.max_total_bytes)?;
    let mut attributes = format!("path=\"{}\"", escape_attribute(&mention.path));
    if let Some((start, end)) = line_label {
        attributes.push_str(&format!(" lines=\"{start}-{end}\""));
    }
    if truncated {
        attributes.push_str(" truncated=\"true\"");
    }
    Ok((format!("<file {attributes}>\n{body}\n</file>"), None))
}

fn directory_block(
    fs: &dyn WorkspaceFs,
    path: &Path,
    mention: &FileMention,
    settings: PromptInputSettings,
    inline_bytes: &mut usize,
) -> Result<String, PromptInputError> {
    let mut entries = fs.list_dir(path).map_err(map_tool_error)?;
    entries.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.cmp(&right.name))
    });
    let total = entries.len();
    let shown = entries.iter().take(settings.max_list_entries);
    let mut listing = String::new();
    for (index, entry) in shown.enumerate() {
        if index > 0 {
            listing.push('\n');
        }
        listing.push_str(&escape_attribute(&entry.name));
        if entry.is_dir {
            listing.push('/');
        }
    }
    if total > settings.max_list_entries {
        listing.push_str(OMITTED_ENTRIES_PREFIX);
        listing.push_str(&(total - settings.max_list_entries).to_string());
        listing.push_str(OMITTED_ENTRIES_SUFFIX);
    }
    add_inline_bytes(inline_bytes, listing.len(), settings.max_total_bytes)?;
    Ok(format!(
        "<directory path=\"{}\">\n{listing}\n</directory>",
        escape_attribute(&mention.path)
    ))
}

fn select_lines(
    content: &str,
    range: LineRange,
    path: &str,
) -> Result<(String, (u64, u64)), PromptInputError> {
    if range.start == 0 {
        return Err(invalid_range(path, "起始行必须大于等于 1"));
    }
    let end = range.end.unwrap_or(range.start);
    if end < range.start {
        return Err(invalid_range(path, "结束行必须大于等于起始行"));
    }
    if end - range.start + 1 > MAX_LINE_RANGE_SPAN {
        return Err(invalid_range(
            path,
            format!("单次行范围不能超过 {MAX_LINE_RANGE_SPAN} 行"),
        ));
    }
    let lines: Vec<&str> = content.lines().collect();
    let total = u64::try_from(lines.len()).unwrap_or(u64::MAX);
    if total > 0 && range.start > total {
        return Err(invalid_range(path, "起始行超出文件总行数"));
    }
    if total == 0 {
        return Ok((String::new(), (range.start, end)));
    }
    let actual_end = end.min(total);
    let start_index = usize::try_from(range.start - 1).unwrap_or(usize::MAX);
    let end_index = usize::try_from(actual_end).unwrap_or(lines.len());
    Ok((
        lines[start_index..end_index].join("\n"),
        (range.start, actual_end),
    ))
}

fn invalid_range(path: &str, reason: impl Into<String>) -> PromptInputError {
    PromptInputError::InvalidLineRange {
        path: path.to_owned(),
        reason: reason.into(),
    }
}

fn add_inline_bytes(used: &mut usize, bytes: usize, max: usize) -> Result<(), PromptInputError> {
    *used = used.saturating_add(bytes);
    if *used > max {
        return Err(PromptInputError::TotalInlineBytesExceeded(max));
    }
    Ok(())
}

fn unique_mentions(mentions: &[FileMention]) -> Vec<FileMention> {
    let mut seen = BTreeSet::new();
    let mut unique = Vec::new();
    for mention in mentions {
        let key = format!(
            "{}\0{}\0{}",
            mention.path,
            mention.line_range.map_or(0, |range| range.start),
            mention.line_range.and_then(|range| range.end).unwrap_or(0)
        );
        if seen.insert(key) {
            unique.push(mention.clone());
        }
    }
    unique
}

fn map_tool_error(error: crate::harness::tools::ToolError) -> PromptInputError {
    match error {
        crate::harness::tools::ToolError::PathOutsideWorkspace(path) => {
            PromptInputError::PathOutsideWorkspace(path)
        }
        crate::harness::tools::ToolError::Io(reason) => PromptInputError::Io(reason),
        other => PromptInputError::Io(other.to_string()),
    }
}
