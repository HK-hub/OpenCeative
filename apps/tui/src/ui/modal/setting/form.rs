//! 单行输入浮层：用途标题、文本与终端光标定位。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::modal::PromptState;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup};
use crate::ui::text::display_width;

/// 输入浮层期望宽度。
const PROMPT_WIDTH: u16 = 72;
/// 输入浮层期望高度。
const PROMPT_HEIGHT: u16 = 8;
/// 边框左侧空白列数。
const PROMPT_TEXT_OFFSET: u16 = 2;
/// 光标竖线符号。
const CURSOR_BAR: &str = "▏";

/// 绘制单行输入浮层。
pub(crate) fn draw_prompt(
    frame: &mut Frame,
    state: &AppState,
    prompt: &PromptState,
    palette: Palette,
) {
    let area = popup(frame.area(), PROMPT_WIDTH, PROMPT_HEIGHT);
    let lines = vec![
        Line::from(Span::styled(
            format!("{}{CURSOR_BAR}", prompt.value),
            Style::default().fg(palette.fg),
        )),
        Line::default(),
        Line::from(Span::styled(
            text(state.locale, Text::PromptHint),
            Style::default().fg(palette.muted),
        )),
    ];
    render_popup(
        frame,
        area,
        text(state.locale, prompt.title),
        lines,
        palette,
    );
    let cursor_x = area
        .x
        .saturating_add(PROMPT_TEXT_OFFSET)
        .saturating_add(display_width(&prompt.value) as u16);
    let cursor_y = area.y.saturating_add(1);
    frame.set_cursor_position((cursor_x, cursor_y));
}
