//! 状态栏条目选择器浮层：条目目录、启用顺序与实时预览。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::app::status_line::StatusItem;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::status_bar::status_spans;
use crate::ui::text::{POINTER_ACTIVE, POINTER_NONE};

/// 启用标记。
const CHECKED: &str = "[x]";
/// 未启用标记。
const UNCHECKED: &str = "[ ]";

/// 绘制状态栏条目选择器。
pub(super) fn draw_statusline(
    frame: &mut Frame,
    state: &AppState,
    items: &[StatusItem],
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 72, 26);
    let mut lines = vec![Line::from(Span::styled(
        format!("{}:", text(state.locale, Text::StatuslinePreview)),
        Style::default().fg(palette.muted),
    ))];
    lines.push(Line::from(status_spans(state, items, palette)));
    lines.push(Line::default());
    for (index, item) in StatusItem::ALL.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let order = items
            .iter()
            .position(|candidate| candidate == item)
            .map(|position| format!("#{position}"))
            .unwrap_or_default();
        let check = if items.contains(item) {
            CHECKED
        } else {
            UNCHECKED
        };
        lines.push(Line::from(Span::styled(
            format!(
                "{marker}{check} {} {order}",
                text(state.locale, item.label())
            ),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::StatuslineHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::StatuslineTitle),
        lines,
        palette,
    );
}
