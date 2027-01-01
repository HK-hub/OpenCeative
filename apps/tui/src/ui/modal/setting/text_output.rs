//! 文本输出查看器：后台任务输出等内容的分页只读展示。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup};
use crate::ui::text::{ELLIPSIS, truncate};

/// 输出查看器期望宽度。
const OUTPUT_WIDTH: u16 = 86;
/// 输出查看器期望高度。
const OUTPUT_HEIGHT: u16 = 24;
/// 边框与提示行占用的行数。
const OUTPUT_CHROME_ROWS: u16 = 5;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;

/// 绘制文本输出查看器。
pub(crate) fn draw_text_output(
    frame: &mut Frame,
    state: &AppState,
    title: Text,
    lines: &[String],
    scroll: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), OUTPUT_WIDTH, OUTPUT_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let max_lines = area.height.saturating_sub(OUTPUT_CHROME_ROWS) as usize;
    let clamp_scroll = scroll.min(lines.len().saturating_sub(1));
    let mut body: Vec<Line> = lines
        .iter()
        .skip(clamp_scroll)
        .take(max_lines)
        .map(|line| {
            Line::from(Span::styled(
                truncate(line, max_width, ELLIPSIS),
                Style::default().fg(palette.fg),
            ))
        })
        .collect();
    body.push(Line::default());
    body.push(Line::from(Span::styled(
        text(state.locale, Text::TextOutputHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(frame, area, text(state.locale, title), body, palette);
}
