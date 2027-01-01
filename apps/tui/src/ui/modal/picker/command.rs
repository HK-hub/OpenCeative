//! 命令面板：按名称过滤斜杠命令并展示说明。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::commands::COMMANDS;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 命令面板期望宽度。
const PALETTE_WIDTH: u16 = 70;
/// 命令面板期望高度。
const PALETTE_HEIGHT: u16 = 18;
/// 最多展示的匹配命令条数。
const MAX_MATCHES: usize = 12;

/// 绘制命令面板。
pub(crate) fn draw_command_palette(
    frame: &mut Frame,
    state: &AppState,
    query: &str,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), PALETTE_WIDTH, PALETTE_HEIGHT);
    let max_width = area.width.saturating_sub(4) as usize;
    let matches: Vec<_> = COMMANDS
        .iter()
        .filter(|command| command.name.contains(query))
        .collect();
    let mut lines = vec![
        Line::from(Span::styled(
            format!("> {query}"),
            Style::default().fg(palette.accent),
        )),
        Line::default(),
    ];
    for (index, command) in matches.iter().take(MAX_MATCHES).enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let body = truncate(
            &format!(
                "{marker}/{}  {}",
                command.name,
                command.description(state.locale)
            ),
            max_width,
            ELLIPSIS,
        );
        lines.push(Line::from(Span::styled(
            body,
            selected_style(palette, index == selected),
        )));
    }
    if matches.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::NoMatchingCommand),
            Style::default().fg(palette.muted),
        )));
    }
    render_popup(
        frame,
        area,
        text(state.locale, Text::CommandPaletteTitle),
        lines,
        palette,
    );
}
