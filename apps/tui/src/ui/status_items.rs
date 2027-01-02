//! 状态栏条目渲染：把状态投影为可选徽标（无数据时静默不渲染）。

use ratatui::style::Color;

use crate::app::state::{ActiveSession, AppState, ConnectionStatus};
use crate::app::status_line::StatusItem;
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::text::{ELLIPSIS, truncate};

/// 条目徽标（文本 + 语义色）。
pub(super) type Badge = (String, Color);

/// 工作目录徽标最大宽度。
const MAX_CWD_WIDTH: usize = 28;

/// 渲染单个条目；条件条目缺少数据时返回 `None`。
pub(super) fn render_item(state: &AppState, item: StatusItem, palette: Palette) -> Option<Badge> {
    match item {
        StatusItem::Connection => Some(connection_badge(state, palette)),
        StatusItem::SessionTitle
        | StatusItem::Mode
        | StatusItem::Agent
        | StatusItem::Model
        | StatusItem::Permission
        | StatusItem::Controller
        | StatusItem::Cwd => session_badge(state, item, palette),
        StatusItem::Context => context_badge(state, palette),
        StatusItem::Tokens | StatusItem::Cost => usage_badge(state, item, palette),
        StatusItem::Inbox
        | StatusItem::Todos
        | StatusItem::Goal
        | StatusItem::Background
        | StatusItem::Subagents
        | StatusItem::Cron
        | StatusItem::Triggers
        | StatusItem::Memory
        | StatusItem::Skills
        | StatusItem::Team => activity_badge(state, item, palette),
        StatusItem::Notifications | StatusItem::Vim => pref_badge(state, item, palette),
    }
}

fn labeled(state: &AppState, item: StatusItem, value: String) -> String {
    format!("{} {}", text(state.locale, item.label()), value)
}

fn connection_badge(state: &AppState, palette: Palette) -> Badge {
    let (label, color) = match state.connection {
        ConnectionStatus::Starting => (text(state.locale, Text::Connecting), palette.warning),
        ConnectionStatus::Connected => (text(state.locale, Text::Connected), palette.success),
        ConnectionStatus::Reconnecting => (text(state.locale, Text::Reconnecting), palette.warning),
        ConnectionStatus::Failed => (text(state.locale, Text::Failed), palette.error),
    };
    (label.to_owned(), color)
}

fn session_badge(state: &AppState, item: StatusItem, palette: Palette) -> Option<Badge> {
    let active = state.active.as_ref()?;
    match item {
        StatusItem::SessionTitle => Some((
            labeled(state, item, active.session.title.clone()),
            palette.fg,
        )),
        StatusItem::Mode => Some((
            labeled(state, item, active.session.mode.clone()),
            palette.fg,
        )),
        StatusItem::Agent => Some((labeled(state, item, agent_value(state, active)), palette.fg)),
        StatusItem::Model => Some((labeled(state, item, model_value(state, active)), palette.fg)),
        StatusItem::Permission => Some((
            labeled(state, item, active.permission_mode.clone()),
            palette.muted,
        )),
        StatusItem::Controller => Some(controller_badge(state, active, palette)),
        StatusItem::Cwd => Some((
            labeled(
                state,
                item,
                truncate(&active.session.cwd, MAX_CWD_WIDTH, ELLIPSIS),
            ),
            palette.muted,
        )),
        _ => None,
    }
}

fn agent_value(state: &AppState, active: &ActiveSession) -> String {
    active
        .session
        .agent_profile
        .clone()
        .unwrap_or_else(|| text(state.locale, Text::DefaultLabel).to_owned())
}

fn model_value(state: &AppState, active: &ActiveSession) -> String {
    if active.model.is_empty() {
        text(state.locale, Text::DefaultModelLabel).to_owned()
    } else {
        active.model.clone()
    }
}

fn controller_badge(state: &AppState, active: &ActiveSession, palette: Palette) -> Badge {
    if active.read_only {
        return (
            labeled(
                state,
                StatusItem::Controller,
                text(state.locale, Text::ControllerReadOnly).to_owned(),
            ),
            palette.warning,
        );
    }
    match active.lease_epoch {
        Some(epoch) => (
            labeled(
                state,
                StatusItem::Controller,
                text_with(
                    state.locale,
                    Text::ControllerActiveEpoch,
                    &[Arg::literal(epoch.to_string())],
                ),
            ),
            palette.muted,
        ),
        None => (
            labeled(
                state,
                StatusItem::Controller,
                text(state.locale, Text::ControllerNone).to_owned(),
            ),
            palette.warning,
        ),
    }
}

fn usage_badge(state: &AppState, item: StatusItem, palette: Palette) -> Option<Badge> {
    let cost = state.active.as_ref()?.cost.as_ref()?;
    let value = match item {
        StatusItem::Tokens => cost
            .input_tokens
            .saturating_add(cost.output_tokens)
            .to_string(),
        StatusItem::Cost => format!("{:.4}$", cost.total_cost_micros as f64 / 1_000_000.0),
        _ => return None,
    };
    Some((labeled(state, item, value), palette.muted))
}

fn context_badge(state: &AppState, palette: Palette) -> Option<Badge> {
    let active = state.active.as_ref()?;
    let used = active.projection.usage.last_context_tokens;
    if used == 0 {
        return None;
    }
    let model_id = active
        .projection
        .usage
        .last_model
        .as_deref()
        .filter(|model| !model.is_empty())
        .unwrap_or(active.model.as_str());
    let window = active
        .models
        .iter()
        .find(|model| model.id == model_id)
        .map(|model| model.capabilities.context_window)
        .filter(|window| *window > 0);
    let value = match window {
        Some(window) => {
            let percent = (used as u128 * 100) / window as u128;
            format!("{used}/{window} ({percent}%)")
        }
        None => used.to_string(),
    };
    Some((labeled(state, StatusItem::Context, value), palette.muted))
}

fn activity_badge(state: &AppState, item: StatusItem, palette: Palette) -> Option<Badge> {
    let count = match item {
        StatusItem::Inbox => state.active.as_ref()?.inbox.len(),
        StatusItem::Todos => state.panels.pending_todos(),
        StatusItem::Background => state.panels.running_background(),
        StatusItem::Cron => state.panels.active_crons(),
        StatusItem::Triggers => state.catalog.enabled_triggers(),
        StatusItem::Memory => state.catalog.memories.len(),
        StatusItem::Skills => state.active.as_ref()?.skills.len(),
        StatusItem::Subagents => subagent_count(state),
        StatusItem::Team => state.panels.team.len(),
        StatusItem::Goal => return goal_badge(state, palette),
        _ => return None,
    };
    if count == 0 {
        return None;
    }
    Some((labeled(state, item, count.to_string()), palette.muted))
}

fn subagent_count(state: &AppState) -> usize {
    let Some(active) = state.active.as_ref() else {
        return 0;
    };
    state
        .sessions
        .iter()
        .filter(|session| session.parent_session_id.as_deref() == Some(active.session.id.as_str()))
        .count()
}

fn goal_badge(state: &AppState, palette: Palette) -> Option<Badge> {
    let goal = state.panels.goal.as_ref()?;
    let value = format!("{}/{}", goal.turn_count, goal.max_turns);
    Some((labeled(state, StatusItem::Goal, value), palette.muted))
}

fn pref_badge(state: &AppState, item: StatusItem, palette: Palette) -> Option<Badge> {
    match item {
        StatusItem::Notifications => {
            let key = if state.settings.notifications {
                Text::LabelOn
            } else {
                Text::LabelOff
            };
            Some((
                labeled(state, item, text(state.locale, key).to_owned()),
                palette.muted,
            ))
        }
        StatusItem::Vim => {
            if !state.settings.vim_mode {
                return None;
            }
            let mode = match state.vim.mode {
                crate::app::vim::VimMode::Insert => "INSERT",
                crate::app::vim::VimMode::Normal => "NORMAL",
            };
            Some((labeled(state, item, mode.to_owned()), palette.muted))
        }
        _ => None,
    }
}
