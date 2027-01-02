//! 用户 Shell 输出浮层。

use oc_protocol::SessionShellStatus;
use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::shell::ShellOutputView;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup};
use crate::ui::text::wrap_text;

/// Shell 输出浮层期望宽度。
const SHELL_POPUP_WIDTH: u16 = 100;
/// Shell 输出浮层期望高度。
const SHELL_POPUP_HEIGHT: u16 = 24;
/// 装饰边框占用列数。
const BORDER_COLUMNS: u16 = 2;
/// 底部提示行数。
const HINT_ROWS: usize = 1;
/// 头部固定行数（命令 + 状态 + 空行）。
const HEADER_ROWS: usize = 3;

/// 绘制 Shell 输出浮层。
pub(crate) fn draw_shell_output(
    frame: &mut Frame,
    state: &AppState,
    view: &ShellOutputView,
    palette: Palette,
) {
    let area = popup(frame.area(), SHELL_POPUP_WIDTH, SHELL_POPUP_HEIGHT);
    let width = area.width.saturating_sub(BORDER_COLUMNS).max(1) as usize;
    let body_rows = area.height.saturating_sub(2).max(1) as usize;
    let header = vec![
        Line::from(Span::styled(
            format!("$ {}", view.command),
            Style::default().fg(palette.accent),
        )),
        Line::from(Span::styled(
            text(state.locale, shell_status_text(view.status)),
            Style::default().fg(match view.status {
                SessionShellStatus::Completed => palette.success,
                SessionShellStatus::Failed => palette.error,
                SessionShellStatus::Cancelled => palette.warning,
            }),
        )),
        Line::default(),
    ];
    let mut output_lines = Vec::new();
    for line in view.output.split('\n') {
        for wrapped in wrap_text(line, width) {
            output_lines.push(Line::from(Span::raw(wrapped)));
        }
    }
    let visible_rows = body_rows.saturating_sub(HEADER_ROWS + HINT_ROWS).max(1);
    let max_scroll = output_lines.len().saturating_sub(visible_rows);
    let scroll = view.scroll.min(max_scroll);
    let mut visible = header;
    visible.extend(output_lines.into_iter().skip(scroll).take(visible_rows));
    visible.push(Line::from(Span::styled(
        text(state.locale, Text::ShellOutputHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::ShellOutputTitle),
        visible,
        palette,
    );
}

fn shell_status_text(status: SessionShellStatus) -> Text {
    match status {
        SessionShellStatus::Completed => Text::ShellStatusCompleted,
        SessionShellStatus::Failed => Text::ShellStatusFailed,
        SessionShellStatus::Cancelled => Text::ShellStatusCancelled,
    }
}
