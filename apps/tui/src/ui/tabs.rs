//! 顶部会话标签栏：打开多个会话时显示，当前会话高亮。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::state::AppState;
use crate::theme::Palette;

const SEPARATOR: &str = " │ ";

/// 绘制会话标签栏。
pub fn draw(frame: &mut Frame, state: &AppState, area: Rect, palette: Palette) {
    if state.tabs.len() <= 1 {
        return;
    }
    let active_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.as_str());
    let mut spans = Vec::new();
    for (index, id) in state.tabs.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(SEPARATOR, Style::default().fg(palette.muted)));
        }
        let title = state
            .sessions
            .iter()
            .find(|session| &session.id == id)
            .map(|session| session.title.clone())
            .unwrap_or_else(|| id.clone());
        let label = format!(" {}. {title} ", index + 1);
        let style = if active_id == Some(id.as_str()) {
            Style::default()
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(palette.muted)
        };
        spans.push(Span::styled(label, style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
