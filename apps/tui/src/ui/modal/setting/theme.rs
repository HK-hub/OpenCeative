//! 主题选择器：明暗与高对比主题列表及当前选中标记。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::{Palette, ThemeMode};
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{POINTER_ACTIVE, POINTER_NONE};

/// 主题选择器期望宽度。
const THEME_WIDTH: u16 = 44;
/// 主题选择器期望高度。
const THEME_HEIGHT: u16 = 12;
/// 当前主题标记。
const CURRENT_MARK: &str = " ●";

/// 绘制主题选择器。
pub(crate) fn draw_theme_picker(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), THEME_WIDTH, THEME_HEIGHT);
    let mut lines = Vec::new();
    for (index, mode) in ThemeMode::ALL.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let current = if *mode == state.theme {
            CURRENT_MARK
        } else {
            ""
        };
        lines.push(Line::from(Span::styled(
            format!("{marker}{}{current}", mode.name()),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::ThemePickerHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::ThemePickerTitle),
        lines,
        palette,
    );
}
