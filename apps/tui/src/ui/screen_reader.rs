//! 屏幕阅读器线性渲染：无边框、无侧栏、逐行纯文本输出。
//!
//! 布局：转录线性文本（占满剩余高度）→ 提示行 → 输入行 → 状态行。
//! 不使用装饰性符号与颜色，仅保留可读前缀；关闭动画（`reduced_motion` 语义由调用方保证）。

use oc_client::TranscriptItem;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::ui::text::wrap_text;

/// 绘制线性文本界面。
pub fn draw(frame: &mut Frame, state: &AppState) {
    let area = frame.area();
    let notice_height: u16 = u16::from(state.notice.is_some());
    let rows = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(notice_height),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);
    let width = area.width.max(8) as usize;
    let lines = linear_lines(state, width);
    let height = rows[0].height as usize;
    let start = lines.len().saturating_sub(height + state.transcript_scroll);
    let visible: Vec<Line> = lines.into_iter().skip(start).take(height).collect();
    frame.render_widget(Paragraph::new(visible).wrap(Wrap { trim: false }), rows[0]);
    if notice_height == 1
        && let Some(notice) = state.notice.as_ref()
    {
        frame.render_widget(
            Paragraph::new(Line::from(notice.render(state.locale))),
            rows[1],
        );
    }
    let prompt = if state.composer.text.is_empty() {
        format!("> {}", text(state.locale, Text::ComposerPlaceholder))
    } else {
        format!("> {}", state.composer.text.replace('\n', " "))
    };
    frame.render_widget(Paragraph::new(Line::from(prompt)), rows[2]);
    frame.render_widget(Paragraph::new(Line::from(status_line(state))), rows[3]);
}

fn linear_lines(state: &AppState, width: usize) -> Vec<Line<'static>> {
    let locale = state.locale;
    let mut lines = Vec::new();
    let Some(active) = state.active.as_ref() else {
        lines.push(Line::from(text(locale, Text::ReaderEmpty)));
        return lines;
    };
    for item in &active.projection.transcript {
        match item {
            TranscriptItem::User { content, .. } => {
                push_linear(&mut lines, text(locale, Text::ReaderUser), content, width);
            }
            TranscriptItem::Assistant { content, .. } => {
                push_linear(
                    &mut lines,
                    text(locale, Text::ReaderAssistant),
                    content,
                    width,
                );
            }
            TranscriptItem::Tool {
                name,
                arguments,
                result,
                ..
            } => {
                let body = format!(
                    "{name} {arguments}{}",
                    result
                        .as_deref()
                        .map(|value| format!(" => {value}"))
                        .unwrap_or_default()
                );
                push_linear(&mut lines, text(locale, Text::ReaderTool), &body, width);
            }
            TranscriptItem::Notice { text: value } => {
                push_linear(&mut lines, text(locale, Text::ReaderNotice), value, width);
            }
            TranscriptItem::Error { text: value } => {
                push_linear(&mut lines, text(locale, Text::ReaderError), value, width);
            }
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(text(locale, Text::ReaderEmpty)));
    }
    lines
}

fn push_linear(lines: &mut Vec<Line<'static>>, prefix: &str, body: &str, width: usize) {
    let prefix = format!("[{prefix}] ");
    let body_lines = wrap_text(body, width.saturating_sub(prefix.len()).max(8));
    for (index, part) in body_lines.into_iter().enumerate() {
        if index == 0 {
            lines.push(Line::from(format!("{prefix}{part}")));
        } else {
            lines.push(Line::from(format!("{}{part}", " ".repeat(prefix.len()))));
        }
    }
}

fn status_line(state: &AppState) -> String {
    let mut parts: Vec<String> = Vec::new();
    let connection = match state.connection {
        crate::app::state::ConnectionStatus::Connected => text(state.locale, Text::Connected),
        crate::app::state::ConnectionStatus::Starting => text(state.locale, Text::Connecting),
        crate::app::state::ConnectionStatus::Reconnecting => {
            text(state.locale, Text::ReconnectingShort)
        }
        crate::app::state::ConnectionStatus::Failed => text(state.locale, Text::Failed),
    };
    parts.push(connection.to_owned());
    if let Some(active) = state.active.as_ref() {
        parts.push(active.session.title.clone());
        parts.push(active.session.mode.clone());
        if active.is_busy() {
            parts.push(text(state.locale, Text::ToolRunning).to_owned());
        }
    }
    parts.join(" | ")
}

/// 便于测试：返回线性状态行文本。
pub fn debug_status_line(state: &AppState) -> String {
    status_line(state)
}

/// 便于测试：返回线性转录纯文本行。
pub fn debug_linear_text(state: &AppState) -> Vec<String> {
    linear_lines(state, 80)
        .into_iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.to_string())
                .collect::<Vec<_>>()
                .join("")
        })
        .collect()
}
