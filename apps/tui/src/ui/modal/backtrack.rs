//! 消息级回溯浮层：列出历史用户消息并从选中消息分叉。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::keys_backtrack::user_messages;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 绘制回溯浮层。
pub(super) fn draw_backtrack(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 78, 20);
    let max_width = area.width.saturating_sub(4) as usize;
    let messages = user_messages(state);
    let mut lines = Vec::new();
    if messages.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::BacktrackEmpty),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, (_, content)) in messages.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let preview = truncate(
            &content.replace('\n', " ⏎ "),
            max_width.saturating_sub(4),
            ELLIPSIS,
        );
        lines.push(Line::from(Span::styled(
            format!("{marker}#{index} {preview}"),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::BacktrackHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::BacktrackTitle),
        lines,
        palette,
    );
}
