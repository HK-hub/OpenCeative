//! 转录时间线浮层（`/timeline`）：按条目列出角色与摘要，Enter 跳转。

use oc_client::TranscriptItem;
use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 时间线浮层期望宽度。
const TIMELINE_WIDTH: u16 = 84;
/// 时间线浮层期望高度。
const TIMELINE_HEIGHT: u16 = 24;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;
/// 角色标签占用的近似列数（含分隔符）。
const ROLE_COLUMNS: usize = 8;

/// 绘制时间线浮层。
pub(crate) fn draw_timeline(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), TIMELINE_WIDTH, TIMELINE_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let locale = state.locale;
    let mut lines = Vec::new();
    let empty = state
        .active
        .as_ref()
        .is_none_or(|active| active.projection.transcript.is_empty());
    if empty {
        lines.push(Line::from(Span::styled(
            text(locale, Text::ReaderEmpty),
            Style::default().fg(palette.muted),
        )));
    } else if let Some(active) = state.active.as_ref() {
        for (index, item) in active.projection.transcript.iter().enumerate() {
            let (role, preview) = entry_parts(item, locale);
            let marker = if index == selected {
                POINTER_ACTIVE
            } else {
                POINTER_NONE
            };
            let body = format!(
                "{marker}#{index} {role} {}",
                truncate(
                    &preview,
                    max_width.saturating_sub(ROLE_COLUMNS + 8),
                    ELLIPSIS
                )
            );
            lines.push(Line::from(Span::styled(
                body,
                selected_style(palette, index == selected),
            )));
        }
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(locale, Text::SearchHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(locale, Text::TranscriptTitle),
        lines,
        palette,
    );
}

/// 条目对应的角色标签与单行摘要。
fn entry_parts(item: &TranscriptItem, locale: crate::i18n::Locale) -> (&'static str, String) {
    match item {
        TranscriptItem::User { content, .. } => (text(locale, Text::ReaderUser), content.clone()),
        TranscriptItem::Assistant { content, .. } => {
            (text(locale, Text::ReaderAssistant), content.clone())
        }
        TranscriptItem::Tool { name, .. } => (text(locale, Text::ReaderTool), name.clone()),
        TranscriptItem::Notice { text: body } => (text(locale, Text::ReaderNotice), body.clone()),
        TranscriptItem::Error { text: body } => (text(locale, Text::ReaderError), body.clone()),
    }
}
