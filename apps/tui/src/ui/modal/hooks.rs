//! Hook 配置浮层（`/hooks`）：键、生效值与说明，支持选择与编辑。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::modal::HooksView;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, truncate};

/// Hooks 浮层期望宽度。
const HOOKS_WIDTH: u16 = 86;
/// Hooks 浮层期望高度。
const HOOKS_HEIGHT: u16 = 24;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;
/// 单条记录说明最多展示列数。
const MAX_DESC_COLUMNS: usize = 40;
/// 列表选中指针。
const POINTER_ACTIVE: &str = "▸ ";
/// 列表未选中占位。
const POINTER_NONE: &str = "  ";

/// 绘制 Hook 配置浮层。
pub(crate) fn draw_hooks(frame: &mut Frame, state: &AppState, view: &HooksView, palette: Palette) {
    let area = popup(frame.area(), HOOKS_WIDTH, HOOKS_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let mut lines = Vec::new();
    if view.entries.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, entry) in view.entries.iter().enumerate() {
        let selected = index == view.selected;
        let marker = if selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{marker}{} = ", entry.key),
                selected_style(palette, selected),
            ),
            Span::styled(
                truncate(&entry.value, max_width / 2, ELLIPSIS),
                if selected {
                    selected_style(palette, true)
                } else {
                    Style::default().fg(palette.fg)
                },
            ),
        ]));
        lines.push(Line::from(Span::styled(
            format!(
                "  {}",
                truncate(
                    &entry.description,
                    MAX_DESC_COLUMNS.min(max_width),
                    ELLIPSIS
                )
            ),
            Style::default().fg(palette.muted),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::HooksHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::HooksTitle),
        lines,
        palette,
    );
}
