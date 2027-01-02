//! 命令面板：按名称过滤斜杠命令并展示说明。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::command_categories::palette_matches;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 命令面板期望宽度。
const PALETTE_WIDTH: u16 = 70;
/// 命令面板期望高度。
const PALETTE_HEIGHT: u16 = 22;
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
    let matches = palette_matches(query, &state.settings.recent_commands);
    let mut lines = vec![
        Line::from(Span::styled(
            format!("> {query}"),
            Style::default().fg(palette.accent),
        )),
        Line::default(),
    ];
    let mut last_category = None;
    for (index, command) in matches.iter().take(MAX_MATCHES).enumerate() {
        if query.is_empty() && last_category != Some(command.category()) {
            let category = command.category();
            last_category = Some(category);
            lines.push(Line::from(Span::styled(
                format!("[{}]", text(state.locale, category.label())),
                Style::default().fg(palette.muted),
            )));
        }
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let description = if query.is_empty() {
            command.description(state.locale).to_owned()
        } else {
            format!(
                "[{}] {}",
                text(state.locale, command.category().label()),
                command.description(state.locale)
            )
        };
        let body = truncate(
            &format!("{marker}/{}  {description}", command.name),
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
