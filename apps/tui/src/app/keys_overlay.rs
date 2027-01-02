//! 模态浮层键位处理（帮助、命令面板、选择器、审批、对话冲突、提问）；
//! T2/T3 新增浮层委托给 `keys_extra` / `keys_settings`。

use crossterm::event::{KeyCode, KeyEvent};
use oc_protocol::config_keys;
use serde_json::json;

use super::event::Effect;
use super::keys_forms::{handle_approval, handle_conflict};
use super::keys_question::handle_question_key;
use super::state::{AppState, Overlay};
use crate::i18n::{LocalizedText, Text};

/// 处理模态浮层中的一次按键。
pub fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Some(overlay) = state.overlay.take() else {
        return Vec::new();
    };
    match overlay {
        Overlay::Help => handle_help(state, key),
        Overlay::Transcript { scroll } => handle_transcript(state, key, scroll),
        Overlay::RawTranscript { scroll } => handle_raw_transcript(state, key, scroll),
        Overlay::HistorySearch {
            query,
            matches,
            selected,
        } => super::keys_history::handle_history_search(state, key, query, matches, selected),
        Overlay::CommandPalette { query, selected } => {
            handle_command_palette(state, key, query, selected)
        }
        Overlay::SessionPicker { query, selected } => {
            handle_session_picker(state, key, query, selected)
        }
        Overlay::ModelPicker { selected } => handle_model_picker(state, key, selected),
        Overlay::ModePicker { selected } => handle_mode_picker(state, key, selected),
        Overlay::AgentPicker { selected } => handle_agent_picker(state, key, selected),
        Overlay::Approval {
            approval,
            explain,
            selected,
        } => handle_approval(state, key, approval, explain, selected),
        Overlay::Question(form) => handle_question_key(state, form, key),
        Overlay::Conflict {
            controller,
            selected,
        } => handle_conflict(state, key, controller, selected),
        Overlay::StopConfirm(confirm) => {
            super::keys_confirm::handle_stop_confirm(state, key, confirm)
        }
        other => super::keys_extra::handle_overlay_extra(state, key, other).unwrap_or_default(),
    }
}

fn handle_help(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if !matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
        state.overlay = Some(Overlay::Help);
    }
    Vec::new()
}

fn handle_transcript(state: &mut AppState, key: KeyEvent, scroll: usize) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => return Vec::new(),
        KeyCode::Up | KeyCode::Char('k') => {
            state.overlay = Some(Overlay::Transcript {
                scroll: scroll.saturating_sub(1),
            });
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.overlay = Some(Overlay::Transcript { scroll: scroll + 1 });
        }
        KeyCode::PageUp => {
            state.overlay = Some(Overlay::Transcript {
                scroll: scroll.saturating_sub(15),
            });
        }
        KeyCode::PageDown => {
            state.overlay = Some(Overlay::Transcript {
                scroll: scroll + 15,
            });
        }
        KeyCode::Home => state.overlay = Some(Overlay::Transcript { scroll: 0 }),
        KeyCode::End => state.overlay = Some(Overlay::Transcript { scroll: usize::MAX }),
        _ => state.overlay = Some(Overlay::Transcript { scroll }),
    }
    Vec::new()
}

fn handle_raw_transcript(state: &mut AppState, key: KeyEvent, scroll: usize) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => return Vec::new(),
        KeyCode::Up | KeyCode::Char('k') => {
            state.overlay = Some(Overlay::RawTranscript {
                scroll: scroll.saturating_sub(1),
            });
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.overlay = Some(Overlay::RawTranscript { scroll: scroll + 1 });
        }
        KeyCode::PageUp => {
            state.overlay = Some(Overlay::RawTranscript {
                scroll: scroll.saturating_sub(15),
            });
        }
        KeyCode::PageDown => {
            state.overlay = Some(Overlay::RawTranscript {
                scroll: scroll + 15,
            });
        }
        KeyCode::Home => state.overlay = Some(Overlay::RawTranscript { scroll: 0 }),
        KeyCode::End => state.overlay = Some(Overlay::RawTranscript { scroll: usize::MAX }),
        _ => state.overlay = Some(Overlay::RawTranscript { scroll }),
    }
    Vec::new()
}

fn command_matches(state: &AppState, query: &str) -> Vec<&'static super::commands::CommandSpec> {
    super::command_categories::palette_matches(query, &state.settings.recent_commands)
}

fn handle_command_palette(
    state: &mut AppState,
    key: KeyEvent,
    mut query: String,
    mut selected: usize,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => {
            let count = command_matches(state, &query).len();
            selected = if count == 0 || selected == 0 {
                count.saturating_sub(1)
            } else {
                selected - 1
            };
        }
        KeyCode::Down => {
            let count = command_matches(state, &query).len();
            if count > 0 {
                selected = (selected + 1) % count;
            }
        }
        KeyCode::Backspace => {
            query.pop();
            selected = 0;
        }
        KeyCode::Char(character)
            if !key
                .modifiers
                .contains(crossterm::event::KeyModifiers::CONTROL) =>
        {
            query.push(character);
            selected = 0;
        }
        KeyCode::Enter => {
            let matches = command_matches(state, &query);
            if let Some(command) = matches.get(selected) {
                let name = command.name;
                state.overlay = None;
                return super::commands_exec::execute_command(state, name, "");
            }
            return Vec::new();
        }
        _ => {}
    }
    state.overlay = Some(Overlay::CommandPalette { query, selected });
    Vec::new()
}

fn handle_session_picker(
    state: &mut AppState,
    key: KeyEvent,
    mut query: String,
    mut selected: usize,
) -> Vec<Effect> {
    let sessions = filtered_sessions(state, &query);
    let count = sessions.len();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Backspace => {
            query.pop();
            selected = 0;
        }
        KeyCode::Char(character)
            if !key
                .modifiers
                .contains(crossterm::event::KeyModifiers::CONTROL) =>
        {
            query.push(character);
            selected = 0;
        }
        KeyCode::Up => {
            selected = if selected == 0 {
                count.saturating_sub(1)
            } else {
                selected - 1
            }
        }
        KeyCode::Down => {
            if count > 0 {
                selected = (selected + 1) % count;
            }
        }
        KeyCode::Enter => {
            if let Some(session) = sessions.get(selected).cloned() {
                return super::tabs::switch(state, &session.id);
            }
            return Vec::new();
        }
        _ => {}
    }
    state.overlay = Some(Overlay::SessionPicker { query, selected });
    Vec::new()
}

/// 按标题/模式/标识过滤会话列表（顺序保持稳定）。
pub fn filtered_sessions(state: &AppState, query: &str) -> Vec<oc_protocol::Session> {
    let query = query.trim().to_ascii_lowercase();
    state
        .sessions
        .iter()
        .filter(|session| {
            query.is_empty()
                || session.title.to_ascii_lowercase().contains(&query)
                || session.mode.to_ascii_lowercase().contains(&query)
                || session.id.to_ascii_lowercase().contains(&query)
        })
        .cloned()
        .collect()
}

fn handle_model_picker(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let models = state
        .active
        .as_ref()
        .map(|active| active.models.clone())
        .unwrap_or_default();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => {
            selected = if selected == 0 {
                models.len().saturating_sub(1)
            } else {
                selected - 1
            }
        }
        KeyCode::Down => {
            if !models.is_empty() {
                selected = (selected + 1) % models.len();
            }
        }
        KeyCode::Enter => {
            if let (Some(model), Some(active)) = (models.get(selected), state.active.as_ref()) {
                let session_id = active.session.id.clone();
                let model_id = model.id.clone();
                state.set_notice(LocalizedText::with_literal(
                    Text::NoticeModelSwitched,
                    model_id.clone(),
                ));
                return vec![Effect::SetSessionConfig {
                    session_id,
                    key: config_keys::HARNESS_DEFAULT_MODEL.to_owned(),
                    value: json!(model_id),
                }];
            }
            return Vec::new();
        }
        _ => {}
    }
    state.overlay = Some(Overlay::ModelPicker { selected });
    Vec::new()
}

fn handle_mode_picker(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let modes = state
        .active
        .as_ref()
        .map(|active| active.modes.clone())
        .unwrap_or_default();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => {
            selected = if selected == 0 {
                modes.len().saturating_sub(1)
            } else {
                selected - 1
            }
        }
        KeyCode::Down => {
            if !modes.is_empty() {
                selected = (selected + 1) % modes.len();
            }
        }
        KeyCode::Enter => {
            return apply_session_update(
                state,
                modes.get(selected).map(|mode| mode.id.clone()),
                None,
            );
        }
        _ => {}
    }
    state.overlay = Some(Overlay::ModePicker { selected });
    Vec::new()
}

fn handle_agent_picker(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let agents = state
        .active
        .as_ref()
        .map(|active| active.agents.clone())
        .unwrap_or_default();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => {
            selected = if selected == 0 {
                agents.len().saturating_sub(1)
            } else {
                selected - 1
            }
        }
        KeyCode::Down => {
            if !agents.is_empty() {
                selected = (selected + 1) % agents.len();
            }
        }
        KeyCode::Enter => {
            return apply_session_update(
                state,
                None,
                agents.get(selected).map(|agent| agent.id.clone()),
            );
        }
        _ => {}
    }
    state.overlay = Some(Overlay::AgentPicker { selected });
    Vec::new()
}

fn apply_session_update(
    state: &mut AppState,
    mode: Option<String>,
    agent_profile: Option<String>,
) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let Some(lease_epoch) = active.lease_epoch() else {
        state.set_notice(Text::NoticeReadOnlyUpdate);
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    vec![Effect::UpdateSession {
        session_id,
        lease_epoch,
        title: None,
        mode,
        agent_profile,
        clear_agent_profile: false,
        cwd: None,
        additional_dirs: None,
    }]
}
