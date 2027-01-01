//! 对话转录渲染：消息、工具卡片、流式草稿与系统提示。

use oc_client::{ToolCallStatus, TranscriptItem};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::state::AppState;
use crate::i18n::{Arg, Locale, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::text::wrap_text;

/// 构建当前会话的转录行（不含外框）。
pub fn transcript_lines(state: &AppState, width: usize) -> Vec<Line<'static>> {
    let width = width.max(10);
    let palette = Palette::for_mode(state.theme);
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if state.clear_transcript {
        lines.push(notice_line(
            text(state.locale, Text::EmptyTranscript),
            palette,
        ));
        return lines;
    }
    for item in &active.projection.transcript {
        match item {
            TranscriptItem::User {
                content,
                attachments,
                ..
            } => {
                push_prefixed(&mut lines, "› ", content, palette.user, width);
                let attachment_note = attachment_summary(attachments.len(), state.locale);
                if let Some(note) = attachment_note {
                    lines.push(Line::from(Span::styled(
                        format!("  {note}"),
                        Style::default().fg(palette.muted),
                    )));
                }
            }
            TranscriptItem::Assistant { content, .. } => {
                push_prefixed(&mut lines, "● ", content, palette.assistant, width);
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
                    push_indented(&mut lines, arguments, palette.muted, width, 4);
                }
                if let Some(result) = result {
                    push_indented(&mut lines, result, palette.muted, width, 4);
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
        lines.push(Line::default());
    }
    let streaming = &active.projection.streaming;
    if !streaming.is_empty() {
        if !streaming.text.is_empty() {
            push_prefixed(&mut lines, "● ", &streaming.text, palette.assistant, width);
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
            format!("… {}", text(state.locale, Text::Thinking)),
            Style::default().fg(palette.muted),
        )));
    }
    if lines.is_empty() {
        lines.push(notice_line(
            text(state.locale, Text::EmptyTranscript),
            palette,
        ));
    }
    lines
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

fn prefix_width(prefix: &str) -> usize {
    crate::ui::text::display_width(prefix)
}

fn attachment_summary(count: usize, locale: Locale) -> Option<String> {
    if count == 0 {
        return None;
    }
    Some(text_with(
        locale,
        Text::AttachmentCount,
        &[Arg::literal(count.to_string())],
    ))
}

fn status_label(status: ToolCallStatus, locale: Locale) -> &'static str {
    match status {
        ToolCallStatus::Running => text(locale, Text::ToolRunning),
        ToolCallStatus::Completed => text(locale, Text::ToolCompleted),
        ToolCallStatus::Failed => text(locale, Text::ToolFailed),
        ToolCallStatus::Cancelled => text(locale, Text::ToolCancelled),
    }
}

/// 绘制对话区。
pub fn draw(frame: &mut Frame, state: &AppState, area: Rect, palette: Palette) {
    let lines = transcript_lines(state, area.width.saturating_sub(2) as usize);
    let height = area.height.saturating_sub(2) as usize;
    let max_scroll = lines.len().saturating_sub(height);
    let scroll = state.transcript_scroll.min(max_scroll);
    let start = lines.len().saturating_sub(height + scroll);
    let visible: Vec<Line> = lines.into_iter().skip(start).take(height).collect();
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
