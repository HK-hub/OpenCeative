//! 面板、主题、规则与文本输出浮层的键位处理。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::modal::{Overlay, PanelKind};
use super::state::AppState;
use crate::i18n::{LocalizedText, Text};
use crate::theme::ThemeMode;

pub(super) fn handle_panel(
    state: &mut AppState,
    key: KeyEvent,
    kind: PanelKind,
    mut selected: usize,
) -> Vec<Effect> {
    let count = panel_len(state, kind);
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Char('p') => {
            state.overlay = Some(Overlay::Panel { kind, selected });
            return panel_toggle_state(state, kind, selected);
        }
        KeyCode::Char('c') => {
            state.overlay = Some(Overlay::Panel { kind, selected });
            return panel_clear(state, kind, selected);
        }
        KeyCode::Char('r') => {
            state.overlay = Some(Overlay::Panel { kind, selected });
            return panel_run(state, kind, selected);
        }
        KeyCode::Char('d') | KeyCode::Delete => {
            state.overlay = Some(Overlay::Panel { kind, selected });
            return panel_delete(state, kind, selected);
        }
        KeyCode::Enter => return panel_enter(state, kind, selected),
        _ => {}
    }
    state.overlay = Some(Overlay::Panel { kind, selected });
    Vec::new()
}

fn panel_len(state: &AppState, kind: PanelKind) -> usize {
    match kind {
        PanelKind::Todo => state.panels.todos.len(),
        PanelKind::Tasks => state.panels.tasks.len(),
        PanelKind::Goal => usize::from(state.panels.goal.is_some()),
        PanelKind::Cron => state.panels.crons.len(),
        PanelKind::Background => state.panels.background.len(),
        PanelKind::Subagents => subagent_sessions(state).len(),
        PanelKind::Team => state.panels.team.len(),
    }
}

fn subagent_sessions(state: &AppState) -> Vec<oc_protocol::Session> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    state
        .sessions
        .iter()
        .filter(|session| session.parent_session_id.as_deref() == Some(active.session.id.as_str()))
        .cloned()
        .collect()
}

fn panel_toggle_state(state: &mut AppState, kind: PanelKind, selected: usize) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    match kind {
        PanelKind::Goal => {
            let Some(lease_epoch) = lease_or_notice(state) else {
                return Vec::new();
            };
            let status = state.panels.goal.as_ref().map(|goal| goal.status);
            let ext = match status {
                Some(oc_protocol::GoalStatus::Active) => EffectExt::GoalPause {
                    session_id,
                    lease_epoch,
                },
                Some(_) => EffectExt::GoalResume {
                    session_id,
                    lease_epoch,
                },
                None => return Vec::new(),
            };
            vec![Effect::Extra(ext)]
        }
        PanelKind::Cron => {
            let Some(cron) = state.panels.crons.get(selected).cloned() else {
                return Vec::new();
            };
            let ext = if cron.status == super::panels::CRON_ACTIVE {
                EffectExt::CronPause {
                    session_id,
                    schedule_id: cron.id,
                }
            } else {
                EffectExt::CronResume {
                    session_id,
                    schedule_id: cron.id,
                }
            };
            vec![Effect::Extra(ext)]
        }
        _ => Vec::new(),
    }
}

fn panel_clear(state: &mut AppState, kind: PanelKind, _selected: usize) -> Vec<Effect> {
    if kind != PanelKind::Goal {
        return Vec::new();
    }
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::GoalClear {
        session_id,
        lease_epoch,
    })]
}

fn panel_run(state: &mut AppState, kind: PanelKind, selected: usize) -> Vec<Effect> {
    if kind != PanelKind::Cron {
        return Vec::new();
    }
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    let Some(cron) = state.panels.crons.get(selected).cloned() else {
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::CronRunNow {
        session_id,
        lease_epoch,
        schedule_id: cron.id,
    })]
}

fn panel_delete(state: &mut AppState, kind: PanelKind, selected: usize) -> Vec<Effect> {
    let Some(session_id) = active_session_id(state) else {
        return Vec::new();
    };
    match kind {
        PanelKind::Tasks => {
            let Some(task) = state.panels.tasks.get(selected).cloned() else {
                return Vec::new();
            };
            vec![Effect::Extra(EffectExt::TaskDelete {
                session_id,
                task_id: task.id,
            })]
        }
        PanelKind::Cron => {
            let Some(cron) = state.panels.crons.get(selected).cloned() else {
                return Vec::new();
            };
            vec![Effect::Extra(EffectExt::CronDelete {
                session_id,
                schedule_id: cron.id,
            })]
        }
        PanelKind::Background => {
            let Some(task) = state.panels.background.get(selected).cloned() else {
                return Vec::new();
            };
            vec![Effect::Extra(EffectExt::BackgroundKill {
                task_id: task.id,
            })]
        }
        _ => Vec::new(),
    }
}

fn panel_enter(state: &mut AppState, kind: PanelKind, selected: usize) -> Vec<Effect> {
    match kind {
        PanelKind::Background => {
            let Some(task) = state.panels.background.get(selected).cloned() else {
                return Vec::new();
            };
            vec![Effect::Extra(EffectExt::BackgroundOutput {
                task_id: task.id,
                offset: 0,
            })]
        }
        PanelKind::Subagents => {
            let sessions = subagent_sessions(state);
            let Some(session) = sessions.get(selected) else {
                return Vec::new();
            };
            let session_id = session.id.clone();
            state.overlay = None;
            vec![Effect::OpenSession {
                session_id,
                after_seq: 0,
            }]
        }
        PanelKind::Team => {
            let Some(member) = state.panels.team.get(selected) else {
                return Vec::new();
            };
            let session_id = member.session_id.clone();
            state.overlay = None;
            vec![Effect::OpenSession {
                session_id,
                after_seq: 0,
            }]
        }
        _ => Vec::new(),
    }
}

pub(super) fn handle_theme_picker(
    state: &mut AppState,
    key: KeyEvent,
    mut selected: usize,
) -> Vec<Effect> {
    let count = ThemeMode::ALL.len();
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count - 1),
        KeyCode::Enter => {
            let theme = ThemeMode::ALL[selected.min(count - 1)];
            state.apply_theme(theme);
            state.overlay = None;
            state.set_notice(LocalizedText::with_literal(
                Text::NoticeThemeApplied,
                theme.name(),
            ));
            return vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
                state.settings.clone(),
            )))];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::ThemePicker { selected });
    Vec::new()
}

pub(super) fn handle_rules(
    state: &mut AppState,
    key: KeyEvent,
    mut selected: usize,
) -> Vec<Effect> {
    let count = state.permission_rules.len();
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Char('d') | KeyCode::Delete => {
            let Some(session_id) = active_session_id(state) else {
                return Vec::new();
            };
            if selected >= state.permission_rules.len() {
                return Vec::new();
            }
            let mut rules = state.permission_rules.clone();
            rules.remove(selected);
            state.permission_rules = rules.clone();
            state.overlay = Some(Overlay::Rules { selected });
            return vec![Effect::Extra(EffectExt::SavePermissionRules {
                session_id,
                rules: serde_json::Value::Array(rules),
            })];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Rules { selected });
    Vec::new()
}

pub(super) fn handle_text_output(
    state: &mut AppState,
    key: KeyEvent,
    title: Text,
    lines: Vec<String>,
    mut scroll: usize,
) -> Vec<Effect> {
    let max_scroll = lines.len().saturating_sub(1);
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => scroll = scroll.saturating_sub(1),
        KeyCode::Down => scroll = (scroll + 1).min(max_scroll),
        KeyCode::PageUp => scroll = scroll.saturating_sub(10),
        KeyCode::PageDown => scroll = (scroll + 10).min(max_scroll),
        _ => {}
    }
    state.overlay = Some(Overlay::TextOutput {
        title,
        lines,
        scroll,
    });
    Vec::new()
}

/// 当前会话标识。
pub fn active_session_id(state: &AppState) -> Option<String> {
    state
        .active
        .as_ref()
        .map(|active| active.session.id.clone())
}

/// 取有效 controller epoch；只读时给出提示并返回 `None`。
pub fn lease_or_notice(state: &mut AppState) -> Option<u64> {
    let lease = state
        .active
        .as_ref()
        .and_then(|active| active.lease_epoch());
    if lease.is_none() {
        state.set_notice(Text::NoticeReadOnlyUpdate);
    }
    lease
}

pub(super) fn handle_search(
    state: &mut AppState,
    key: KeyEvent,
    query: String,
    matches: Vec<super::modal::SearchMatch>,
    mut selected: usize,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(matches.len().saturating_sub(1)),
        KeyCode::Enter => {
            if let Some(hit) = matches.get(selected) {
                state.transcript_jump = Some(hit.item_index);
                state.transcript_scroll = 0;
            }
            state.overlay = None;
            return Vec::new();
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Search {
        query,
        matches,
        selected,
    });
    Vec::new()
}

pub(super) fn inbox_len(state: &AppState) -> usize {
    state
        .active
        .as_ref()
        .map(|active| active.inbox.len())
        .unwrap_or(0)
}
