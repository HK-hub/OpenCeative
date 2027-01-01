//! T2/T3 浮层渲染：Inbox、检查点、搜索、会话面板、主题、规则、设置、输入与输出。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::overlay_state::PanelKind;
use crate::app::panels::CRON_ACTIVE;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::overlay::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 绘制 Inbox 队列面板。
pub fn draw_inbox(frame: &mut Frame, state: &AppState, selected: usize, palette: Palette) {
    let area = popup(frame.area(), 80, 22);
    let max_width = area.width.saturating_sub(4) as usize;
    let mut lines = Vec::new();
    let Some(active) = state.active.as_ref() else {
        render_popup(
            frame,
            area,
            text(state.locale, Text::InboxTitle),
            lines,
            palette,
        );
        return;
    };
    if let Some(pause) = active.inbox_paused.as_ref() {
        lines.push(Line::from(Span::styled(
            format!("⏸ {} ({})", pause.reason, pause.paused_at_ms),
            Style::default().fg(palette.warning),
        )));
    }
    if active.inbox.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, item) in active.inbox.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let priority = if item.priority == oc_protocol::InboxPriority::Immediate {
            "!"
        } else {
            " "
        };
        let delivery = item.delivery.as_str();
        let content = truncate(
            &item.content.replace('\n', " ⏎ "),
            max_width.saturating_sub(16),
            ELLIPSIS,
        );
        let line = format!("{marker}{priority} #{} [{}] {content}", item.seq, delivery);
        lines.push(Line::from(Span::styled(
            line,
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::InboxHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::InboxTitle),
        lines,
        palette,
    );
}

/// 绘制检查点选择器。
pub fn draw_checkpoints(frame: &mut Frame, state: &AppState, selected: usize, palette: Palette) {
    let area = popup(frame.area(), 78, 22);
    let max_width = area.width.saturating_sub(4) as usize;
    let mut lines = Vec::new();
    if state.checkpoints.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, checkpoint) in state.checkpoints.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let label = checkpoint.label.as_deref().unwrap_or("-");
        let line = truncate(
            &format!(
                "{marker}#{} {} · {} · files={} · {label}",
                checkpoint.ordinal,
                checkpoint.kind.as_str(),
                checkpoint.workspace_status.as_str(),
                checkpoint.file_count
            ),
            max_width,
            ELLIPSIS,
        );
        lines.push(Line::from(Span::styled(
            line,
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::CheckpointsHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::CheckpointsTitle),
        lines,
        palette,
    );
}

/// 绘制检查点预览。
pub fn draw_checkpoint_preview(
    frame: &mut Frame,
    state: &AppState,
    preview: &oc_protocol::CheckpointPreview,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 78, 22);
    let max_width = area.width.saturating_sub(4) as usize;
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "#{} · messages -{}",
            preview.checkpoint.ordinal, preview.messages_to_hide
        ),
        Style::default().fg(palette.muted),
    )));
    if preview.todos_changed {
        lines.push(Line::from(Span::styled(
            "todos changed",
            Style::default().fg(palette.warning),
        )));
    }
    for change in preview.files.iter().take(8) {
        let symbol = match change.kind {
            oc_protocol::CheckpointFileChangeKind::Added => "+",
            oc_protocol::CheckpointFileChangeKind::Modified => "M",
            oc_protocol::CheckpointFileChangeKind::Deleted => "-",
        };
        lines.push(Line::from(Span::styled(
            truncate(
                &format!("  {symbol} {} ({})", change.path, change.bytes),
                max_width,
                ELLIPSIS,
            ),
            Style::default().fg(palette.fg),
        )));
    }
    if preview.files.len() > 8 {
        lines.push(Line::from(Span::styled(
            format!("  … +{}", preview.files.len() - 8),
            Style::default().fg(palette.muted),
        )));
    }
    lines.push(Line::default());
    let options = ["restore all", "conversation only", "cancel"];
    for (index, label) in options.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        lines.push(Line::from(Span::styled(
            format!("{marker}{label}"),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::CheckpointPreviewHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::CheckpointPreviewTitle),
        lines,
        palette,
    );
}

/// 绘制转录搜索。
pub fn draw_search(
    frame: &mut Frame,
    state: &AppState,
    query: &str,
    matches: &[crate::app::overlay_state::SearchMatch],
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 80, 22);
    let max_width = area.width.saturating_sub(4) as usize;
    let mut lines = vec![Line::from(Span::styled(
        format!("/{query} ({} hits)", matches.len()),
        Style::default().fg(palette.muted),
    ))];
    for (index, hit) in matches.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        lines.push(Line::from(Span::styled(
            truncate(&format!("{marker}{}", hit.preview), max_width, ELLIPSIS),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::SearchHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::SearchTitle),
        lines,
        palette,
    );
}

/// 绘制会话面板（Todo/Tasks/Goal/Cron/Background/Subagents）。
pub fn draw_panel(
    frame: &mut Frame,
    state: &AppState,
    kind: PanelKind,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 80, 22);
    let max_width = area.width.saturating_sub(4) as usize;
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

fn panel_entries(state: &AppState, kind: PanelKind) -> (Text, Text, Vec<String>) {
    let locale = state.locale;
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
        PanelKind::Subagents => {
            let entries = subagent_entries(state, locale);
            (Text::PanelTitleSubagents, Text::SubagentsPanelHint, entries)
        }
    }
}

fn subagent_entries(state: &AppState, locale: crate::i18n::Locale) -> Vec<String> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let _ = locale;
    state
        .sessions
        .iter()
        .filter(|session| session.parent_session_id.as_deref() == Some(active.session.id.as_str()))
        .map(|session| format!("{} · {} · {}", session.title, session.mode, session.id))
        .collect()
}
