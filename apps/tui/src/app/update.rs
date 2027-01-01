//! TUI 事件 reducer：`AppEvent -> (AppState 变更, Vec<Effect>)`。

use oc_client::{ClientEvent, ControllerStatus, ProjectionDirty};
use oc_protocol::config_keys;

use super::commands_exec::DEFAULT_SESSION_MODE;
use super::event::{AppEvent, Effect};
use super::keys::handle_key;
use super::state::{ActiveSession, AppState, ConnectionStatus, Overlay, QuestionFocus};
use crate::i18n::{LocalizedText, Text};

/// 处理一个应用事件并返回需要执行的副作用。
pub fn update(state: &mut AppState, event: AppEvent) -> Vec<Effect> {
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
        AppEvent::Resize | AppEvent::Tick => Vec::new(),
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
        AppEvent::SessionsLoaded(sessions) => {
            state.sessions = sessions;
            if state.active.is_none() {
                if state.sessions.is_empty() && !state.auto_session_attempted {
                    if let Some(project) = state.projects.first() {
                        state.auto_session_attempted = true;
                        return vec![Effect::CreateSession {
                            project_id: project.id.clone(),
                            title: LocalizedText::new(Text::NewSessionTitle).render(state.locale),
                            mode: DEFAULT_SESSION_MODE.to_owned(),
                        }];
                    }
                } else if let Some(session) = state.sessions.last() {
                    return vec![Effect::OpenSession {
                        session_id: session.id.clone(),
                        after_seq: 0,
                    }];
                }
            }
            Vec::new()
        }
        AppEvent::SessionLoaded {
            session,
            messages,
            approvals,
            questions,
            last_seq,
        } => {
            let previous = state.active.as_ref();
            let mut active = ActiveSession::new(session.clone());
            if let Some(previous) = previous {
                active.models = previous.models.clone();
                active.modes = previous.modes.clone();
                active.agents = previous.agents.clone();
                active.skills = previous.skills.clone();
            }
            active.projection.rebuild_from_snapshot(
                session.clone(),
                &messages,
                approvals,
                questions,
                last_seq,
            );
            let session_id = session.id.clone();
            let project_id = session.project_id.clone();
            state.active = Some(active);
            state.overlay = None;
            state.transcript_scroll = 0;
            state.sync_connection_phase();
            let mut effects = vec![
                Effect::ClaimController(session_id.clone()),
                Effect::LoadSkills(project_id),
                Effect::LoadCost(Some(session_id.clone())),
            ];
            if state
                .active
                .as_ref()
                .is_some_and(|active| active.models.is_empty())
            {
                effects.push(Effect::LoadModels);
            }
            if state
                .active
                .as_ref()
                .is_some_and(|active| active.modes.is_empty())
            {
                effects.push(Effect::LoadModes);
            }
            if state
                .active
                .as_ref()
                .is_some_and(|active| active.agents.is_empty())
            {
                effects.push(Effect::LoadAgents);
            }
            effects
        }
        AppEvent::SessionUpdated(session) => {
            if let Some(active) = state.active.as_mut()
                && active.session.id == session.id
            {
                active.sync_session(session.clone());
            }
            if let Some(existing) = state
                .sessions
                .iter_mut()
                .find(|existing| existing.id == session.id)
            {
                *existing = session;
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
            state.set_notice(LocalizedText::with_literal(Text::NoticeConfigUpdated, key));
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
            match result {
                Ok(ControllerStatus::Leased { lease_epoch }) => {
                    if let Some(active) = state.active.as_mut() {
                        active.lease_epoch = Some(lease_epoch);
                        active.read_only = false;
                    }
                    if matches!(state.overlay, Some(Overlay::Conflict { .. })) {
                        state.overlay = None;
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
            Vec::new()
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
    }
}

fn apply_client_event(state: &mut AppState, event: ClientEvent) -> Vec<Effect> {
    let Some(active) = state.active.as_mut() else {
        return Vec::new();
    };
    let session_id = active.session.id.clone();
    let dirty = active.projection.apply(event);
    let effects = apply_dirty(&session_id, dirty);
    if let Some(projected) = active.projection.session.clone() {
        active.sync_session(projected);
    }
    effects
}

fn apply_dirty(session_id: &str, dirty: ProjectionDirty) -> Vec<Effect> {
    let mut effects = Vec::new();
    if dirty.approvals {
        effects.push(Effect::RefreshApprovals(session_id.to_owned()));
    }
    if dirty.questions {
        effects.push(Effect::RefreshQuestions(session_id.to_owned()));
    }
    if dirty.resync {
        effects.push(Effect::ResyncSession(session_id.to_owned()));
    }
    effects
}

fn sync_approvals(state: &mut AppState, approvals: Vec<oc_protocol::ApprovalRequest>) {
    let Some(active) = state.active.as_mut() else {
        return;
    };
    active.projection.set_approvals(approvals);
    let pending = active
        .projection
        .approvals
        .iter()
        .find(|approval| approval.decision.is_none())
        .cloned();
    match &mut state.overlay {
        Some(Overlay::Approval {
            approval,
            explain,
            selected,
        }) => match pending {
            Some(pending) if pending.id == approval.id => {}
            Some(pending) => {
                *approval = pending;
                *explain = None;
                *selected = 0;
            }
            None => state.overlay = None,
        },
        Some(_) => {}
        None => {
            if let Some(approval) = pending {
                state.overlay = Some(Overlay::Approval {
                    approval,
                    explain: None,
                    selected: 0,
                });
            }
        }
    }
}

fn sync_questions(state: &mut AppState, questions: Vec<oc_protocol::PendingQuestion>) {
    let Some(active) = state.active.as_mut() else {
        return;
    };
    active.projection.set_questions(questions);
    let pending = active.projection.questions.first().cloned();
    match &mut state.overlay {
        Some(Overlay::Question(form)) => {
            let still_pending = pending
                .as_ref()
                .is_some_and(|question| question.id == form.question.id);
            if !still_pending {
                state.overlay = pending
                    .map(|question| Overlay::Question(super::state::QuestionForm::new(question)));
            }
        }
        Some(_) => {}
        None => {
            if let Some(question) = pending {
                state.overlay = Some(Overlay::Question(super::state::QuestionForm::new(question)));
            }
        }
    }
}

fn normalize_paste(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
