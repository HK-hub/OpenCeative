//! 帮助浮层：快捷键分组说明与全部斜杠命令清单。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::commands::COMMANDS;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup};

/// 帮助浮层期望宽度。
const HELP_WIDTH: u16 = 74;
/// 帮助浮层期望高度。
const HELP_HEIGHT: u16 = 22;
/// 命令名对齐宽度。
const COMMAND_NAME_WIDTH: usize = 12;

/// 绘制帮助浮层。
pub(crate) fn draw_help(frame: &mut Frame, state: &AppState, palette: Palette) {
    let area = popup(frame.area(), HELP_WIDTH, HELP_HEIGHT);
    let mut lines = vec![
        Line::from(Span::styled(
            text(state.locale, Text::HelpLineComposer),
            Style::default().fg(palette.fg),
        )),
        Line::from(Span::styled(
            text(state.locale, Text::HelpLineNavigation),
            Style::default().fg(palette.fg),
        )),
        Line::from(Span::styled(
            text(state.locale, Text::HelpLineEditing),
            Style::default().fg(palette.fg),
        )),
        Line::default(),
        Line::from(Span::styled(
            text(state.locale, Text::Help),
            Style::default().fg(palette.accent),
        )),
    ];
    for command in COMMANDS {
        lines.push(Line::from(vec![
            Span::styled(
                format!("  /{:<COMMAND_NAME_WIDTH$}", command.name),
                Style::default().fg(palette.accent),
            ),
            Span::raw(command.description(state.locale)),
        ]));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::HelpCloseHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(frame, area, text(state.locale, Text::Help), lines, palette);
}
