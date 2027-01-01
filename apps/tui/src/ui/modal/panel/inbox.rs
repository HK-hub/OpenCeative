//! Inbox 队列浮层：暂停状态、优先级、投递语义与待处理消息。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// Inbox 浮层期望宽度。
const INBOX_WIDTH: u16 = 80;
/// Inbox 浮层期望高度。
const INBOX_HEIGHT: u16 = 22;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;
/// 每条消息固定前缀占用的列数（指针、优先级、序号、投递语义）。
const ENTRY_PREFIX_COLUMNS: usize = 16;
/// 立即投递消息的优先级标记。
const PRIORITY_IMMEDIATE: &str = "!";
/// 非立即投递消息的占位。
const PRIORITY_NORMAL: &str = " ";
/// 多行内容折叠符。
const NEWLINE_MARK: &str = " ⏎ ";

/// 绘制 Inbox 队列浮层。
pub(crate) fn draw_inbox(frame: &mut Frame, state: &AppState, selected: usize, palette: Palette) {
    let area = popup(frame.area(), INBOX_WIDTH, INBOX_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let mut lines = Vec::new();
    let Some(active) = state.active.as_ref() else {
        render_popup(
            frame,
            area,
            text(state.locale, Text::InboxTitle),
            lines,
            palette,
        );
        return;
    };
    if let Some(pause) = active.inbox_paused.as_ref() {
        lines.push(Line::from(Span::styled(
            format!("⏸ {} ({})", pause.reason, pause.paused_at_ms),
            Style::default().fg(palette.warning),
        )));
    }
    if active.inbox.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, item) in active.inbox.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let priority = if item.priority == oc_protocol::InboxPriority::Immediate {
            PRIORITY_IMMEDIATE
        } else {
            PRIORITY_NORMAL
        };
        let delivery = item.delivery.as_str();
        let content = truncate(
            &item.content.replace('\n', NEWLINE_MARK),
            max_width.saturating_sub(ENTRY_PREFIX_COLUMNS),
            ELLIPSIS,
        );
        let line = format!("{marker}{priority} #{} [{delivery}] {content}", item.seq);
        lines.push(Line::from(Span::styled(
            line,
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::InboxHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::InboxTitle),
        lines,
        palette,
    );
}
