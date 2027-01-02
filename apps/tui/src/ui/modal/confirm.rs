//! 删除会话确认浮层（`/delete`）：展示会话标题并要求 `y` 确认。

use ratatui::Frame;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::modal::DeleteConfirm;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup};

/// 确认浮层期望宽度。
const CONFIRM_WIDTH: u16 = 70;
/// 确认浮层期望高度。
const CONFIRM_HEIGHT: u16 = 10;

/// 绘制删除确认浮层。
pub(crate) fn draw_delete_confirm(
    frame: &mut Frame,
    state: &AppState,
    confirm: &DeleteConfirm,
    palette: Palette,
) {
    let area = popup(frame.area(), CONFIRM_WIDTH, CONFIRM_HEIGHT);
    let locale = state.locale;
    let lines = vec![
        Line::from(Span::styled(
            format!("{}: {}", text(locale, Text::LabelSession), confirm.title),
            Style::default().fg(palette.fg),
        )),
        Line::from(Span::styled(
            format!(
                "{}: {}",
                text(locale, Text::LabelSession),
                confirm.session_id
            ),
            Style::default().fg(palette.muted),
        )),
        Line::default(),
        Line::from(Span::styled(
            text(locale, Text::ConfirmDeleteSession),
            Style::default()
                .fg(palette.warning)
                .add_modifier(Modifier::BOLD),
        )),
    ];
    render_popup(
        frame,
        area,
        text(locale, Text::NoticeSessionDeleted),
        lines,
        palette,
    );
}
