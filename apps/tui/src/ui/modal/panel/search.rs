//! 转录搜索浮层：查询串、命中条数与命中预览列表。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::modal::SearchMatch;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 搜索浮层期望宽度。
const SEARCH_WIDTH: u16 = 80;
/// 搜索浮层期望高度。
const SEARCH_HEIGHT: u16 = 22;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;

/// 绘制转录搜索浮层。
pub(crate) fn draw_search(
    frame: &mut Frame,
    state: &AppState,
    query: &str,
    matches: &[SearchMatch],
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), SEARCH_WIDTH, SEARCH_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let mut lines = vec![Line::from(Span::styled(
        format!("/{query} ({} hits)", matches.len()),
        Style::default().fg(palette.muted),
    ))];
    for (index, hit) in matches.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        lines.push(Line::from(Span::styled(
            truncate(&format!("{marker}{}", hit.preview), max_width, ELLIPSIS),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::SearchHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::SearchTitle),
        lines,
        palette,
    );
}
