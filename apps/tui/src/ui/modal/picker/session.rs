//! 会话选择器：关键字过滤、当前/子代理/分叉标记与切换提示。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::keys_overlay::filtered_sessions;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::picker::shared::push_picker;
use crate::ui::modal::popup::{popup, render_popup};

/// 会话选择器期望宽度。
const PICKER_WIDTH: u16 = 74;
/// 会话选择器期望高度。
const PICKER_HEIGHT: u16 = 18;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;

/// 绘制会话选择器。
pub(crate) fn draw_session_picker(
    frame: &mut Frame,
    state: &AppState,
    query: &str,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), PICKER_WIDTH, PICKER_HEIGHT);
    let active_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.as_str());
    let entries: Vec<(String, String)> = filtered_sessions(state, query)
        .iter()
        .map(|session| {
            let mut tags: Vec<&str> = Vec::new();
            if active_id == Some(session.id.as_str()) {
                tags.push(text(state.locale, Text::SessionTagActive));
            }
            if session.parent_session_id.is_some() {
                tags.push(text(state.locale, Text::SessionTagSubagent));
            }
            if session.forked_from_session_id.is_some() {
                tags.push(text(state.locale, Text::SessionTagFork));
            }
            if state.archived_sessions.iter().any(|id| id == &session.id) {
                tags.push(text(state.locale, Text::SessionTagArchived));
            }
            let detail = if tags.is_empty() {
                format!("{} · {}", session.mode, session.id)
            } else {
                format!("[{}] {} · {}", tags.join(","), session.mode, session.id)
            };
            (session.title.clone(), detail)
        })
        .collect();
    let mut lines = vec![Line::from(Span::styled(
        format!("> {query}"),
        Style::default().fg(palette.accent),
    ))];
    if entries.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::SessionPickerNoMatch),
            Style::default().fg(palette.muted),
        )));
    }
    push_picker(
        &mut lines,
        &entries,
        selected.min(entries.len().saturating_sub(1)),
        area.width.saturating_sub(BORDER_COLUMNS) as usize,
        state.locale,
        palette,
    );
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::SessionPickerHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::SessionPicker),
        lines,
        palette,
    );
}
