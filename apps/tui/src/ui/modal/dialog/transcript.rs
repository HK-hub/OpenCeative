//! 转录 pager：铺满终端的只读全文视图。

use ratatui::Frame;
use ratatui::layout::Rect;

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::chat::transcript_lines;
use crate::ui::modal::popup::render_popup;

/// 转录视图相对终端边缘的内缩量。
const TRANSCRIPT_INSET: u16 = 1;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 2;

/// 绘制转录 pager。
pub(crate) fn draw_transcript(
    frame: &mut Frame,
    state: &AppState,
    scroll: usize,
    palette: Palette,
) {
    let outer = frame.area();
    let area = Rect::new(
        outer.x.saturating_add(TRANSCRIPT_INSET),
        outer.y.saturating_add(TRANSCRIPT_INSET),
        outer.width.saturating_sub(TRANSCRIPT_INSET * 2),
        outer.height.saturating_sub(TRANSCRIPT_INSET * 2),
    );
    let lines = transcript_lines(state, area.width.saturating_sub(BORDER_COLUMNS) as usize);
    let height = area.height.saturating_sub(BORDER_COLUMNS) as usize;
    let max_scroll = lines.len().saturating_sub(height);
    let offset = scroll.min(max_scroll);
    let visible: Vec<_> = lines.into_iter().skip(offset).take(height).collect();
    render_popup(
        frame,
        area,
        text(state.locale, Text::TranscriptTitle),
        visible,
        palette,
    );
}
