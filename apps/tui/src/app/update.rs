//! TUI 事件 reducer：`AppEvent -> (AppState 变更, Vec<Effect>)`。

use oc_client::ControllerStatus;
use oc_protocol::config_keys;

use super::event::{AppEvent, Effect};
use super::keys::handle_key;
use super::state::{AppState, ConnectionStatus, Overlay, QuestionFocus};
use super::update_sync::{
    apply_client_event, normalize_paste, on_tick, resize_terminal_if_visible, sync_approvals,
    sync_questions,
};
use crate::i18n::{LocalizedText, Text};

/// 处理一个应用事件并返回需要执行的副作用。
pub fn update(state: &mut AppState, event: AppEvent) -> Vec<Effect> {
    match super::update_extra::handle(state, event) {
        Ok(effects) => effects,
        Err(other) => update_core(state, *other),
    }
}

/// 取得 controller 后，把启动参数中的附加目录合并写回当前会话。
fn pending_cli_merge_effect(state: &mut AppState) -> Option<Effect> {
    if !state.pending_cli_merge {
        return None;
    }
    let (session_id, lease_epoch) = {
        let active = state.active.as_ref()?;
        (active.session.id.clone(), active.lease_epoch()?)
    };
    let merged = state.desired_additional_dirs();
    state.pending_cli_merge = false;
    if merged == state.additional_dirs {
        return None;
    }
    state.additional_dirs = merged.clone();
    Some(Effect::UpdateSession {
        session_id,
        lease_epoch,
        title: None,
        mode: None,
        agent_profile: None,
        clear_agent_profile: false,
        cwd: None,
        additional_dirs: Some(merged),
    })
}

/// 核心事件 reducer（T1 范围）。
fn update_core(state: &mut AppState, event: AppEvent) -> Vec<Effect> {
    if matches!(
        &event,
        AppEvent::SessionsLoaded { .. }
            | AppEvent::SessionLoaded { .. }
            | AppEvent::SessionUpdated(_)
            | AppEvent::SessionArchived { .. }
            | AppEvent::SessionDeleted(_)
    ) {
        return super::update_session::handle(state, event);
    }
    match event {
        AppEvent::Key(key) => handle_key(state, key),
        AppEvent::Paste(text) => {
            let text = normalize_paste(&text);
            if let Some(Overlay::Question(form)) = state.overlay.as_mut() {
                match form.focus {
                    QuestionFocus::Custom => {
                        if let Some(custom) = form.custom.get_mut(form.current) {
                            custom.push_str(&text);
                        }
                    }
                    QuestionFocus::Supplement => form.supplement.push_str(&text),
                    QuestionFocus::Options => {}
                }
                return Vec::new();
            }
            state.composer.insert_str(&text);
            let effect = super::keys::refresh_completion(state);
            effect.into_iter().collect()
        }
        AppEvent::Resize => resize_terminal_if_visible(state),
        AppEvent::Tick => on_tick(state),
        AppEvent::CoreReady(_) => {
            state.connection = ConnectionStatus::Connected;
            state.connection_message = None;
            state.sync_connection_phase();
            vec![Effect::LoadProjects, Effect::LoadSessions]
        }
        AppEvent::CoreFailed(message) => {
            state.connection = ConnectionStatus::Failed;
            state.connection_message = Some(message);
            state.sync_connection_phase();
            Vec::new()
        }
        AppEvent::ProjectsLoaded(projects) => {
            state.projects = projects;
            if state.projects.is_empty() && !state.bootstrapped {
                state.bootstrapped = true;
                if let Ok(cwd) = std::env::current_dir() {
                    let name = cwd
                        .file_name()
                        .map(|value| value.to_string_lossy().into_owned())
                        .filter(|value| !value.trim().is_empty())
                        .unwrap_or_else(|| "workspace".to_owned());
                    return vec![Effect::AddProject {
                        path: cwd.to_string_lossy().into_owned(),
                        name,
                    }];
                }
            }
            Vec::new()
        }
        AppEvent::SessionConfigLoaded {
            permission_mode,
            model,
        } => {
            if let Some(active) = state.active.as_mut() {
                active.permission_mode = permission_mode;
                active.model = model;
            }
            Vec::new()
        }
        AppEvent::ConfigApplied { key, value } => {
            if let Some(active) = state.active.as_mut() {
                if key == config_keys::HARNESS_DEFAULT_MODEL {
                    active.model = value.as_str().unwrap_or_default().to_owned();
                } else if key == config_keys::PERMISSION_MODE {
                    active.permission_mode = value.as_str().unwrap_or_default().to_owned();
                }
            }
            state.set_notice(LocalizedText::with_literal(
                Text::NoticeConfigUpdated,
                key.clone(),
            ));
            if key == config_keys::PERMISSION_RULES {
                let session_id = state
                    .active
                    .as_ref()
                    .map(|active| active.session.id.clone());
                return session_id
                    .map(|session_id| {
                        vec![Effect::Extra(
                            super::effect_extra::EffectExt::LoadPermissionRules { session_id },
                        )]
                    })
                    .unwrap_or_default();
            }
            if key.starts_with("hooks.") {
                let session_id = state
                    .active
                    .as_ref()
                    .map(|active| active.session.id.clone());
                return vec![Effect::Extra(super::effect_extra::EffectExt::LoadHooks {
                    session_id,
                })];
            }
            Vec::new()
        }
        AppEvent::ControllerChecked { session_id, result } => {
            let matches = state
                .active
                .as_ref()
                .is_some_and(|active| active.session.id == session_id);
            if !matches {
                return Vec::new();
            }
            let mut effects = Vec::new();
            match result {
                Ok(ControllerStatus::Leased { lease_epoch }) => {
                    if let Some(active) = state.active.as_mut() {
                        active.lease_epoch = Some(lease_epoch);
                        active.read_only = false;
                    }
                    if matches!(state.overlay, Some(Overlay::Conflict { .. })) {
                        state.overlay = None;
                    }
                    if let Some(effect) = pending_cli_merge_effect(state) {
                        effects.push(effect);
                    }
                }
                Ok(ControllerStatus::Conflict { controller }) => {
                    if let Some(active) = state.active.as_mut() {
                        active.read_only = true;
                    }
                    state.overlay = Some(Overlay::Conflict {
                        controller,
                        selected: 0,
                    });
                }
                Err(message) => state.set_notice(LocalizedText::with_literal(
                    Text::NoticeControllerFailed,
                    message,
                )),
            }
            effects
        }
        AppEvent::ControllerTakenOver {
            session_id,
            lease_epoch,
        } => {
            if let Some(active) = state.active.as_mut()
                && active.session.id == session_id
            {
                active.lease_epoch = Some(lease_epoch);
                active.read_only = false;
            }
            state.overlay = None;
            state.set_notice(Text::NoticeTakeoverDone);
            if state
                .active
                .as_ref()
                .is_some_and(|active| active.session.id == session_id)
                && let Some(effect) = pending_cli_merge_effect(state)
            {
                return vec![effect];
            }
            Vec::new()
        }
        AppEvent::ClientEvent(event) => apply_client_event(state, event),
        AppEvent::EventStreamError(message) => {
            state.connection = ConnectionStatus::Reconnecting;
            state.connection_message = Some(message);
            state.sync_connection_phase();
            Vec::new()
        }
        AppEvent::EventStreamReconnected => {
            state.connection = ConnectionStatus::Connected;
            state.connection_message = None;
            state.sync_connection_phase();
            Vec::new()
        }
        AppEvent::ApprovalsLoaded(approvals) => {
            sync_approvals(state, approvals);
            Vec::new()
        }
        AppEvent::QuestionsLoaded(questions) => {
            sync_questions(state, questions);
            Vec::new()
        }
        AppEvent::ModelsLoaded(models) => {
            if let Some(active) = state.active.as_mut() {
                active.models = models;
            }
            Vec::new()
        }
        AppEvent::ModesLoaded(modes) => {
            if let Some(active) = state.active.as_mut() {
                active.modes = modes;
            }
            Vec::new()
        }
        AppEvent::AgentsLoaded(agents) => {
            if let Some(active) = state.active.as_mut() {
                active.agents = agents;
            }
            Vec::new()
        }
        AppEvent::SkillsLoaded(skills) => {
            if let Some(active) = state.active.as_mut() {
                active.skills = skills;
            }
            Vec::new()
        }
        AppEvent::CostLoaded(cost) => {
            if let Some(active) = state.active.as_mut() {
                active.cost = Some(cost);
            }
            Vec::new()
        }
        AppEvent::FilesSearched(files) => {
            state.file_search.files = files.clone();
            if let Some(completion) = state.composer.completion.as_mut()
                && completion.kind == super::state::CompletionKind::File
            {
                completion.loading = false;
                completion.items = files
                    .iter()
                    .map(|file| super::state::CompletionItem {
                        label: format!("@{}", file.path),
                        detail: file.name.clone(),
                        insert: format!("@{}", file.path),
                    })
                    .collect();
                completion.selected = 0;
            }
            Vec::new()
        }
        AppEvent::RpcFailed { context, message } => {
            state.set_notice(LocalizedText::failure(context, message));
            Vec::new()
        }
        AppEvent::Notice(message) => {
            state.notice = Some(message);
            Vec::new()
        }
        _ => Vec::new(),
    }
}
