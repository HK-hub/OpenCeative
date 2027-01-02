//! 会话列表面板：Todo / Task / Goal / Cron / Background / Subagents。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::modal::PanelKind;
use crate::app::panels::CRON_ACTIVE;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 列表面板期望宽度。
const PANEL_WIDTH: u16 = 80;
/// 列表面板期望高度。
const PANEL_HEIGHT: u16 = 22;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;

/// 绘制会话列表面板。
pub(crate) fn draw_panel(
    frame: &mut Frame,
    state: &AppState,
    kind: PanelKind,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), PANEL_WIDTH, PANEL_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let (title_key, hint_key, entries) = panel_entries(state, kind);
    let mut lines = Vec::new();
    if entries.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, entry) in entries.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        lines.push(Line::from(Span::styled(
            truncate(&format!("{marker}{entry}"), max_width, ELLIPSIS),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, hint_key),
        Style::default().fg(palette.muted),
    )));
    render_popup(frame, area, text(state.locale, title_key), lines, palette);
}

/// 返回面板标题、操作提示与行内容。
fn panel_entries(state: &AppState, kind: PanelKind) -> (Text, Text, Vec<String>) {
    match kind {
        PanelKind::Todo => {
            let entries = state
                .panels
                .todos
                .iter()
                .map(|todo| {
                    let mark = match todo.status {
                        oc_protocol::TodoStatus::Pending => "[ ]",
                        oc_protocol::TodoStatus::InProgress => "[~]",
                        oc_protocol::TodoStatus::Completed => "[x]",
                    };
                    format!("{mark} {}", todo.content)
                })
                .collect();
            (Text::PanelTitleTodo, Text::PanelHint, entries)
        }
        PanelKind::Tasks => {
            let entries = state
                .panels
                .tasks
                .iter()
                .map(|task| format!("[{}] {} {}", task.status, task.subject, task.id))
                .collect();
            (Text::PanelTitleTasks, Text::TasksPanelHint, entries)
        }
        PanelKind::Goal => {
            let entries = state
                .panels
                .goal
                .as_ref()
                .map(|goal| {
                    vec![format!(
                        "{} · turns {}/{} · tokens {}",
                        goal.objective, goal.turn_count, goal.max_turns, goal.tokens_used
                    )]
                })
                .unwrap_or_default();
            (Text::PanelTitleGoal, Text::GoalPanelHint, entries)
        }
        PanelKind::Cron => {
            let entries = state
                .panels
                .crons
                .iter()
                .map(|cron| {
                    let mark = if cron.status == CRON_ACTIVE {
                        "▶"
                    } else {
                        "⏸"
                    };
                    format!(
                        "{mark} {} `{}` {}",
                        cron.name, cron.cron_expression, cron.status
                    )
                })
                .collect();
            (Text::PanelTitleCron, Text::CronPanelHint, entries)
        }
        PanelKind::Background => {
            let entries = state
                .panels
                .background
                .iter()
                .map(|task| format!("[{}] {} {}", task.status, task.command, task.id))
                .collect();
            (
                Text::PanelTitleBackground,
                Text::BackgroundPanelHint,
                entries,
            )
        }
        PanelKind::Subagents => (
            Text::PanelTitleSubagents,
            Text::SubagentsPanelHint,
            subagent_entries(state),
        ),
        PanelKind::Team => (
            Text::PanelTitleTeam,
            Text::TeamPanelHint,
            team_entries(state),
        ),
        PanelKind::Worktrees => (
            Text::PanelTitleWorktrees,
            Text::WorktreesPanelHint,
            worktree_entries(state),
        ),
    }
}

/// Worktree 条目（状态、名称、分支、路径）。
fn worktree_entries(state: &AppState) -> Vec<String> {
    state
        .panels
        .worktrees
        .iter()
        .map(|worktree| {
            format!(
                "[{}] {} · {} · {}",
                worktree.status, worktree.name, worktree.branch, worktree.path
            )
        })
        .collect()
}

/// 团队花名册条目（名称、角色、状态、会话标识）。
fn team_entries(state: &AppState) -> Vec<String> {
    state
        .panels
        .team
        .iter()
        .map(|member| {
            format!(
                "[{}] {} · {} · {}",
                member.status, member.name, member.role, member.session_id
            )
        })
        .collect()
}

/// 列出当前会话的子代理会话。
fn subagent_entries(state: &AppState) -> Vec<String> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    state
        .sessions
        .iter()
        .filter(|session| session.parent_session_id.as_deref() == Some(active.session.id.as_str()))
        .map(|session| format!("{} · {} · {}", session.title, session.mode, session.id))
        .collect()
}
