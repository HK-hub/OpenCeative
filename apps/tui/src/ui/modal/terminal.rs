//! 终端面板渲染：vt100 屏幕内容、多 tab 标题栏与输入模式光标。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;

/// 绘制终端面板（全屏）。
pub fn draw(frame: &mut Frame, state: &AppState, palette: Palette) {
    let area = frame.area();
    let inner = Rect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };
    state
        .terminal
        .view_size
        .set(Some((inner.width.max(1), inner.height.max(1))));
    let title = terminal_title(state);
    let block = Block::bordered()
        .border_style(Style::default().fg(palette.accent))
        .title(title);
    frame.render_widget(block, area);
    let Some(tab) = state.terminal.current() else {
        let hint = Line::from(Span::styled(
            text(state.locale, Text::NoticeTerminalNoTabs),
            Style::default().fg(palette.muted),
        ));
        frame.render_widget(Paragraph::new(vec![hint]), inner);
        return;
    };
    let screen = tab.parser.screen();
    let (cursor_row, cursor_col) = screen.cursor_position();
    let body_rows = inner.height.saturating_sub(1) as usize;
    let contents = screen.contents();
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(body_rows + 1);
    for row in contents.lines().take(body_rows) {
        lines.push(Line::from(Span::raw(row.to_owned())));
    }
    while lines.len() < body_rows {
        lines.push(Line::default());
    }
    let hint_key = if state.terminal.input_mode {
        Text::TerminalInputHint
    } else {
        Text::TerminalHint
    };
    lines.push(Line::from(Span::styled(
        text(state.locale, hint_key),
        Style::default().fg(if state.terminal.input_mode {
            palette.warning
        } else {
            palette.muted
        }),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
    if state.terminal.input_mode && tab.is_running() {
        let x = inner
            .x
            .saturating_add(cursor_col.min(inner.width.saturating_sub(1)));
        let y = inner
            .y
            .saturating_add(cursor_row.min(inner.height.saturating_sub(1)));
        frame.set_cursor_position((x, y));
    }
}

fn terminal_title(state: &AppState) -> Line<'static> {
    let label = text(state.locale, Text::TerminalTitle);
    if state.terminal.tabs.is_empty() {
        return Line::from(Span::raw(format!(" {label} ")));
    }
    Line::from(Span::raw(format!(
        " {label} {}/{} ",
        state.terminal.active + 1,
        state.terminal.tabs.len()
    )))
}
