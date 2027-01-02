//! 对话转录渲染：Markdown 助手消息、工具卡片（含 diff）、流式草稿与系统提示。

use oc_client::{ToolCallStatus, TranscriptItem};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::state::AppState;
use crate::i18n::{Arg, Locale, Text, text, text_with};
use crate::theme::{Palette, ThemeMode};
use crate::ui::diff::{looks_like_diff, push_diff_lines};
use crate::ui::markdown::markdown_lines;
use crate::ui::text::wrap_text;

/// 转录布局：行内容 + 每个转录条目对应的起始行。
pub struct TranscriptLayout {
    /// 渲染后的行。
    pub lines: Vec<Line<'static>>,
    /// 条目下标 → 起始行号。
    pub item_offsets: Vec<usize>,
}

/// 构建当前会话的转录行（不含外框）。
pub fn transcript_lines(state: &AppState, width: usize) -> Vec<Line<'static>> {
    transcript_layout(state, width).lines
}

/// 构建转录布局（含条目行偏移，用于搜索跳转）。
pub fn transcript_layout(state: &AppState, width: usize) -> TranscriptLayout {
    let start_item = if state.inline_mode && !state.clear_transcript {
        let total = state
            .active
            .as_ref()
            .map_or(0, |active| active.projection.transcript.len());
        state.inline_committed_items.min(total)
    } else {
        0
    };
    transcript_layout_from(state, width, start_item)
}

/// 渲染单个转录条目（用于内联 scrollback 提交）。
pub fn transcript_item_lines(
    state: &AppState,
    item: &TranscriptItem,
    width: usize,
) -> Vec<Line<'static>> {
    let width = width.max(10);
    let palette = Palette::for_mode(state.theme);
    let dark = !matches!(state.theme, ThemeMode::Light);
    let mut lines = Vec::new();
    push_item(&mut lines, state, item, width, palette, dark);
    lines.push(Line::default());
    lines
}

/// 构建从指定条目下标开始的转录布局。
pub fn transcript_layout_from(
    state: &AppState,
    width: usize,
    start_item: usize,
) -> TranscriptLayout {
    let width = width.max(10);
    let palette = Palette::for_mode(state.theme);
    let dark = !matches!(state.theme, ThemeMode::Light);
    let Some(active) = state.active.as_ref() else {
        return TranscriptLayout {
            lines: Vec::new(),
            item_offsets: Vec::new(),
        };
    };
    let mut lines = Vec::new();
    let transcript = &active.projection.transcript;
    let start_item = start_item.min(transcript.len());
    let mut item_offsets = vec![0; start_item];
    if state.clear_transcript {
        lines.push(notice_line(
            text(state.locale, Text::EmptyTranscript),
            palette,
        ));
        return TranscriptLayout {
            lines,
            item_offsets,
        };
    }
    for item in transcript.iter().skip(start_item) {
        item_offsets.push(lines.len());
        push_item(&mut lines, state, item, width, palette, dark);
        lines.push(Line::default());
    }
    let streaming = &active.projection.streaming;
    if !streaming.is_empty() {
        if !streaming.text.is_empty() {
            push_markdown(&mut lines, &streaming.text, width, palette, dark);
        }
        for reasoning in streaming.reasoning.iter().filter(|value| !value.is_empty()) {
            push_prefixed(&mut lines, "… ", reasoning, palette.muted, width);
        }
        for draft in &streaming.tool_calls {
            let label = if draft.name.is_empty() {
                "⚙ tool".to_owned()
            } else {
                format!("⚙ {}", draft.name)
            };
            lines.push(Line::from(Span::styled(
                label,
                Style::default().fg(palette.tool),
            )));
            if !draft.arguments.is_empty() {
                push_indented(&mut lines, &draft.arguments, palette.muted, width, 4);
            }
        }
        lines.push(Line::default());
    } else if active.is_busy() {
        lines.push(Line::from(Span::styled(
            thinking_label(state),
            Style::default().fg(palette.muted),
        )));
    }
    if lines.is_empty() && !(state.inline_mode && start_item > 0) {
        lines.push(notice_line(
            text(state.locale, Text::EmptyTranscript),
            palette,
        ));
    }
    TranscriptLayout {
        lines,
        item_offsets,
    }
}

fn push_item(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    item: &TranscriptItem,
    width: usize,
    palette: Palette,
    dark: bool,
) {
    match item {
        TranscriptItem::User {
            content,
            attachments,
            ..
        } => {
            push_prefixed(lines, "› ", content, palette.user, width);
            if let Some(note) = attachment_summary(attachments, state.locale) {
                lines.push(Line::from(Span::styled(
                    format!("  {note}"),
                    Style::default().fg(palette.muted),
                )));
            }
        }
        TranscriptItem::Assistant { content, .. } => {
            push_markdown(lines, content, width, palette, dark);
        }
        TranscriptItem::Tool {
            name,
            arguments,
            result,
            status,
            ..
        } => {
            let label = format!("⚙ {name} [{}]", status_label(*status, state.locale));
            lines.push(Line::from(Span::styled(
                label,
                Style::default()
                    .fg(palette.tool)
                    .add_modifier(Modifier::BOLD),
            )));
            if !arguments.trim().is_empty() {
                push_indented(lines, arguments, palette.muted, width, 4);
            }
            if let Some(result) = result {
                if looks_like_diff(result) {
                    push_diff_lines(lines, result, width, palette, 4);
                } else {
                    push_indented(lines, result, palette.muted, width, 4);
                }
            }
        }
        TranscriptItem::Notice { text: value } => {
            lines.push(notice_line(value, palette));
        }
        TranscriptItem::Error { text: value } => {
            lines.push(Line::from(Span::styled(
                format!("✗ {value}"),
                Style::default().fg(palette.error),
            )));
        }
    }
}

fn thinking_label(state: &AppState) -> String {
    let base = text(state.locale, Text::Thinking);
    if state.settings.reduced_motion {
        return format!("… {base}");
    }
    let dots = ".".repeat((state.animation_frame % 3 + 1) as usize);
    format!("… {base}{dots}")
}

/// Markdown 助手消息：首行加 `● ` 前缀，后续行缩进两格。
fn push_markdown(
    lines: &mut Vec<Line<'static>>,
    content: &str,
    width: usize,
    palette: Palette,
    dark: bool,
) {
    let body_width = width.saturating_sub(2);
    let rendered = markdown_lines(content, body_width, palette, dark);
    let mut first = true;
    for line in rendered {
        let mut spans: Vec<Span<'static>> = Vec::new();
        if first {
            spans.push(Span::styled("● ", Style::default().fg(palette.assistant)));
            first = false;
        } else {
            spans.push(Span::raw("  "));
        }
        spans.extend(line.spans);
        lines.push(Line::from(spans));
    }
}

fn push_prefixed(
    lines: &mut Vec<Line<'static>>,
    prefix: &'static str,
    text: &str,
    color: ratatui::style::Color,
    width: usize,
) {
    let content_width = width.saturating_sub(prefix_width(prefix));
    for (index, part) in wrap_text(text, content_width).into_iter().enumerate() {
        if index == 0 {
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(color)),
                Span::raw(part),
            ]));
        } else {
            lines.push(Line::from(format!(
                "{}{}",
                " ".repeat(prefix_width(prefix)),
                part
            )));
        }
    }
}

fn push_indented(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    color: ratatui::style::Color,
    width: usize,
    indent: usize,
) {
    let content_width = width.saturating_sub(indent);
    for part in wrap_text(text, content_width).into_iter().take(6) {
        lines.push(Line::from(Span::styled(
            format!("{}{}", " ".repeat(indent), part),
            Style::default().fg(color),
        )));
    }
}

fn notice_line(value: &str, palette: Palette) -> Line<'static> {
    Line::from(Span::styled(
        format!("· {value}"),
        Style::default().fg(palette.muted),
    ))
}

/// 绘制对话区。
pub fn draw(frame: &mut Frame, state: &AppState, area: Rect, palette: Palette) {
    let width = area.width.saturating_sub(2) as usize;
    let layout = transcript_layout(state, width);
    let height = area.height.saturating_sub(2) as usize;
    let max_scroll = layout.lines.len().saturating_sub(height);
    let scroll = if let Some(item_index) = state.transcript_jump {
        let line = layout.item_offsets.get(item_index).copied().unwrap_or(0);
        layout
            .lines
            .len()
            .saturating_sub(height)
            .saturating_sub(line)
    } else {
        state.transcript_scroll.min(max_scroll)
    };
    let start = layout.lines.len().saturating_sub(height + scroll);
    let visible: Vec<Line> = layout.lines.into_iter().skip(start).take(height).collect();
    let paragraph = Paragraph::new(visible)
        .block(
            ratatui::widgets::Block::bordered()
                .border_style(Style::default().fg(palette.border))
                .title(title_text(state, palette)),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, area);
}

fn title_text(state: &AppState, palette: Palette) -> Line<'static> {
    let Some(active) = state.active.as_ref() else {
        return Line::from(Span::styled(
            text(state.locale, Text::AppTitle),
            Style::default().fg(palette.accent),
        ));
    };
    let controller = if active.read_only {
        text(state.locale, Text::ControllerReadOnly)
    } else if active.lease_epoch.is_some() {
        text(state.locale, Text::ControllerActive)
    } else {
        text(state.locale, Text::ControllerNone)
    };
    Line::from(Span::styled(
        format!(
            " {} · {} · {} ",
            active.session.title, active.session.mode, controller
        ),
        Style::default().fg(palette.accent),
    ))
}

fn prefix_width(prefix: &str) -> usize {
    crate::ui::text::display_width(prefix)
}

fn attachment_summary(
    attachments: &[oc_protocol::MessageAttachment],
    locale: Locale,
) -> Option<String> {
    if attachments.is_empty() {
        return None;
    }
    let names: Vec<String> = attachments
        .iter()
        .map(|attachment| match attachment.name.as_deref() {
            Some(name) if !name.is_empty() => name.to_owned(),
            _ => attachment.mime_type.clone(),
        })
        .collect();
    let summary = text_with(
        locale,
        Text::AttachmentCount,
        &[Arg::literal(attachments.len().to_string())],
    );
    Some(format!("{summary} {}", names.join(", ")))
}

fn status_label(status: ToolCallStatus, locale: Locale) -> &'static str {
    match status {
        ToolCallStatus::Running => text(locale, Text::ToolRunning),
        ToolCallStatus::Completed => text(locale, Text::ToolCompleted),
        ToolCallStatus::Failed => text(locale, Text::ToolFailed),
        ToolCallStatus::Cancelled => text(locale, Text::ToolCancelled),
    }
}
