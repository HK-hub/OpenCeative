//! 纯文本转录 pager（`/raw`）：不解析 Markdown、不做工具卡片着色，便于复制。

use oc_client::{ToolCallStatus, TranscriptItem};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::render_popup;

const RAW_INSET: u16 = 1;
const RAW_BORDER_COLUMNS: u16 = 2;

/// 绘制纯文本转录 pager。
pub(crate) fn draw_raw_transcript(
    frame: &mut Frame,
    state: &AppState,
    scroll: usize,
    palette: Palette,
) {
    let outer = frame.area();
    let area = Rect::new(
        outer.x.saturating_add(RAW_INSET),
        outer.y.saturating_add(RAW_INSET),
        outer.width.saturating_sub(RAW_INSET * 2),
        outer.height.saturating_sub(RAW_INSET * 2),
    );
    let lines = raw_lines(state);
    let height = area.height.saturating_sub(RAW_BORDER_COLUMNS) as usize;
    let max_scroll = lines.len().saturating_sub(height);
    let offset = scroll.min(max_scroll);
    let visible: Vec<_> = lines.into_iter().skip(offset).take(height).collect();
    render_popup(
        frame,
        area,
        text(state.locale, Text::RawTranscriptTitle),
        visible,
        palette,
    );
}

fn raw_lines(state: &AppState) -> Vec<Line<'static>> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for item in &active.projection.transcript {
        match item {
            TranscriptItem::User { content, .. } => {
                push_raw(&mut lines, "> ", content);
            }
            TranscriptItem::Assistant { content, .. } => {
                push_raw(&mut lines, "", content);
            }
            TranscriptItem::Tool {
                name,
                arguments,
                result,
                status,
                ..
            } => {
                let label = match status {
                    ToolCallStatus::Running => Text::ToolRunning,
                    ToolCallStatus::Completed => Text::ToolCompleted,
                    ToolCallStatus::Failed => Text::ToolFailed,
                    ToolCallStatus::Cancelled => Text::ToolCancelled,
                };
                lines.push(Line::from(format!(
                    "[tool {name}] {}",
                    text(state.locale, label)
                )));
                if !arguments.trim().is_empty() {
                    push_raw(&mut lines, "  ", arguments);
                }
                if let Some(result) = result {
                    push_raw(&mut lines, "  ", result);
                }
            }
            TranscriptItem::Notice { text } => {
                lines.push(Line::from(format!(
                    "[{}] {text}",
                    text_for(state, Text::ReaderNotice)
                )));
            }
            TranscriptItem::Error { text } => {
                lines.push(Line::from(format!(
                    "[{}] {text}",
                    text_for(state, Text::ReaderError)
                )));
            }
        }
    }
    lines
}

fn push_raw(lines: &mut Vec<Line<'static>>, prefix: &str, content: &str) {
    for line in content.lines() {
        lines.push(Line::from(format!("{prefix}{line}")));
    }
}

fn text_for(state: &AppState, key: Text) -> &'static str {
    text(state.locale, key)
}
