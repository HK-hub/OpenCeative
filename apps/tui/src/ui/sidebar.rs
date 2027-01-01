//! 侧栏：会话列表与当前选中态。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 侧栏标题内边距。
const TITLE_PADDING: &str = " ";
/// 会话次行缩进。
const SESSION_INDENT: &str = "    ";
/// 标题/模式行预留宽度（指针 + 边距）。
const RESERVED_WIDTH: u16 = 4;

/// 绘制侧栏。
pub fn draw(frame: &mut Frame, state: &AppState, area: Rect, palette: Palette) {
    let block = Block::bordered()
        .border_style(Style::default().fg(palette.border))
        .title(format!(
            "{TITLE_PADDING}{}{TITLE_PADDING}",
            text(state.locale, Text::Sessions)
        ));
    let inner_width = area.width.saturating_sub(2) as usize;
    let max_width = inner_width.saturating_sub(RESERVED_WIDTH as usize);
    let mut lines: Vec<Line> = Vec::new();
    if state.sessions.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::NoSessions),
            Style::default().fg(palette.muted),
        )));
    } else {
        lines.extend(session_lines(state, max_width, palette));
    }
    if let Some(badges) = badge_line(state, max_width) {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            badges,
            Style::default().fg(palette.muted),
        )));
    }
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// 侧栏徽标：Inbox / 待办 / 目标 / 后台 / 子代理计数。
fn badge_line(state: &AppState, max_width: usize) -> Option<String> {
    let active = state.active.as_ref()?;
    let mut parts: Vec<String> = Vec::new();
    if !active.inbox.is_empty() {
        parts.push(format!("✉{}", active.inbox.len()));
    }
    let todos = state.panels.pending_todos();
    if todos > 0 {
        parts.push(format!("☑{todos}"));
    }
    if state.panels.has_active_goal() {
        parts.push("◎".to_owned());
    }
    let background = state.panels.running_background();
    if background > 0 {
        parts.push(format!("⚙{background}"));
    }
    let subagents = state
        .sessions
        .iter()
        .filter(|session| session.parent_session_id.as_deref() == Some(active.session.id.as_str()))
        .count();
    if subagents > 0 {
        parts.push(format!("◈{subagents}"));
    }
    if parts.is_empty() {
        return None;
    }
    Some(truncate(&parts.join(" "), max_width, ELLIPSIS))
}

/// 构建会话条目行。
fn session_lines(state: &AppState, max_width: usize, palette: Palette) -> Vec<Line<'static>> {
    let active_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.as_str());
    let mut lines = Vec::with_capacity(state.sessions.len() * 2);
    for session in &state.sessions {
        let selected = active_id == Some(session.id.as_str());
        let marker = if selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let title = truncate(&session.title, max_width, ELLIPSIS);
        let mut style = Style::default().fg(if selected { palette.accent } else { palette.fg });
        if selected {
            style = style.add_modifier(Modifier::BOLD);
        }
        lines.push(Line::from(Span::styled(format!("{marker}{title}"), style)));
        lines.push(Line::from(Span::styled(
            format!(
                "{SESSION_INDENT}{}",
                truncate(&session.mode, max_width, ELLIPSIS)
            ),
            Style::default().fg(palette.muted),
        )));
    }
    lines
}
