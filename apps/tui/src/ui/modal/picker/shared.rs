//! 列表选择器共用渲染：空态占位与「标签 + 详情」两列列表。

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::i18n::{Locale, Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::selected_style;
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 追加选择器列表；条目为空时渲染空态文案。
pub(crate) fn push_picker(
    lines: &mut Vec<Line>,
    entries: &[(String, String)],
    selected: usize,
    max_width: usize,
    locale: Locale,
    palette: Palette,
) {
    if entries.is_empty() {
        lines.push(Line::from(Span::styled(
            text(locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
        return;
    }
    for (index, (label, detail)) in entries.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let body = truncate(&format!("{marker}{label}  {detail}"), max_width, ELLIPSIS);
        lines.push(Line::from(Span::styled(
            body,
            selected_style(palette, index == selected),
        )));
    }
}
