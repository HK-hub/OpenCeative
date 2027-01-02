//! 输入历史搜索浮层渲染。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

const HISTORY_WIDTH: u16 = 76;
const HISTORY_HEIGHT: u16 = 18;
const MAX_MATCHES: usize = 10;

/// 绘制历史搜索浮层。
pub(crate) fn draw_history_search(
    frame: &mut Frame,
    state: &AppState,
    query: &str,
    matches: &[usize],
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), HISTORY_WIDTH, HISTORY_HEIGHT);
    let max_width = area.width.saturating_sub(4) as usize;
    let mut lines = vec![
        Line::from(Span::styled(
            format!("> {query}"),
            Style::default().fg(palette.accent),
        )),
        Line::default(),
    ];
    if matches.is_empty() {
        let key = if state.composer.history.is_empty() {
            Text::NoHistory
        } else {
            Text::EmptyList
        };
        lines.push(Line::from(Span::styled(
            text(state.locale, key),
            Style::default().fg(palette.muted),
        )));
    }
    for (position, index) in matches.iter().take(MAX_MATCHES).enumerate() {
        let Some(entry) = state.composer.history.get(*index) else {
            continue;
        };
        let marker = if position == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let compact = entry.split_whitespace().collect::<Vec<_>>().join(" ");
        let body = truncate(&format!("{marker}{compact}"), max_width, ELLIPSIS);
        lines.push(Line::from(Span::styled(
            body,
            selected_style(palette, position == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::HistorySearchHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::HistorySearchTitle),
        lines,
        palette,
    );
}
