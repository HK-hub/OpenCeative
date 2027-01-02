//! 会话生命周期事件 reducer：加载、更新、归档与删除。

use super::commands_exec::DEFAULT_SESSION_MODE;
use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::event::AppEvent;
use super::state::{ActiveSession, AppState};
use crate::i18n::{LocalizedText, Text};

/// 处理会话生命周期事件；调用方只在本模块负责的事件上分派。
pub(super) fn handle(state: &mut AppState, event: AppEvent) -> Vec<Effect> {
    match event {
        AppEvent::SessionsLoaded { sessions, archived } => {
            handle_sessions_loaded(state, sessions, archived)
        }
        event @ AppEvent::SessionLoaded { .. } => handle_session_loaded(state, event),
        AppEvent::SessionUpdated(session) => handle_session_updated(state, session),
        AppEvent::SessionArchived {
            session_id,
            archived,
        } => {
            state
                .archived_sessions
                .retain(|existing| existing != &session_id);
            if archived {
                state.archived_sessions.push(session_id);
            }
            state.set_notice(if archived {
                Text::NoticeSessionArchived
            } else {
                Text::NoticeSessionUnarchived
            });
            vec![Effect::LoadSessions]
        }
        AppEvent::SessionDeleted(session_id) => handle_session_deleted(state, session_id),
        _ => Vec::new(),
    }
}

fn handle_sessions_loaded(
    state: &mut AppState,
    sessions: Vec<oc_protocol::Session>,
    archived: Vec<String>,
) -> Vec<Effect> {
    state.sessions = sessions;
    state.archived_sessions = archived;
    let mut effects = Vec::new();
    if state.reconcile_tabs(&state.sessions.clone()) {
        effects.push(Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        ))));
    }
    if state.active.is_none() {
        if state.sessions.is_empty() && !state.auto_session_attempted {
            if let Some(project) = state.projects.first() {
                state.auto_session_attempted = true;
                effects.push(Effect::CreateSession {
                    project_id: project.id.clone(),
                    title: LocalizedText::new(Text::NewSessionTitle).render(state.locale),
                    mode: DEFAULT_SESSION_MODE.to_owned(),
                    additional_dirs: state.desired_additional_dirs(),
                });
                return effects;
            }
        } else if let Some(session) = state.sessions.last() {
            effects.push(Effect::OpenSession {
                session_id: session.id.clone(),
                after_seq: 0,
            });
            return effects;
        }
    }
    effects
}

fn handle_session_loaded(state: &mut AppState, event: AppEvent) -> Vec<Effect> {
    let AppEvent::SessionLoaded {
        session,
        messages,
        approvals,
        questions,
        last_seq,
        summary,
    } = event
    else {
        return Vec::new();
    };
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
    if let Some(summary) = summary.as_deref() {
        active.projection.apply_summary(summary);
    }
    let session_id = session.id.clone();
    let project_id = session.project_id.clone();
    state.additional_dirs = session.additional_dirs.clone();
    state.pending_cli_merge = state
        .cli_add_dirs
        .iter()
        .any(|dir| !state.additional_dirs.contains(dir));
    state.active = Some(active);
    state.inline_committed_items = 0;
    let tabs_changed = state.ensure_tab(&session_id);
    super::drafts::load_for_session(state, &session_id);
    state.overlay = None;
    state.transcript_scroll = 0;
    state.sync_connection_phase();
    let mut effects = vec![
        Effect::ClaimController(session_id.clone()),
        Effect::LoadSkills(project_id),
        Effect::LoadCost(Some(session_id.clone())),
        Effect::Extra(EffectExt::LoadInbox(session_id.clone())),
        Effect::Extra(EffectExt::LoadPanels(session_id.clone())),
        Effect::Extra(EffectExt::LoadCatalog {
            session_id: session_id.clone(),
        }),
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
    if state.pending_rewind {
        state.pending_rewind = false;
        effects.push(Effect::Extra(EffectExt::LoadCheckpoints(session_id)));
    }
    if tabs_changed {
        effects.push(Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        ))));
    }
    effects
}

fn handle_session_updated(state: &mut AppState, session: oc_protocol::Session) -> Vec<Effect> {
    if let Some(active) = state.active.as_mut()
        && active.session.id == session.id
    {
        active.sync_session(session.clone());
    }
    if state
        .active
        .as_ref()
        .is_some_and(|active| active.session.id == session.id)
    {
        state.additional_dirs = session.additional_dirs.clone();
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

fn handle_session_deleted(state: &mut AppState, session_id: String) -> Vec<Effect> {
    state.sessions.retain(|session| session.id != session_id);
    state
        .archived_sessions
        .retain(|existing| existing != &session_id);
    let was_active = state
        .active
        .as_ref()
        .is_some_and(|active| active.session.id == session_id);
    if was_active {
        state.active = None;
        state.overlay = None;
    }
    let tabs_changed = state.remove_tab(&session_id);
    let draft_changed = super::drafts::remove_for_session(state, &session_id);
    state.set_notice(Text::NoticeSessionDeleted);
    let mut effects = vec![Effect::LoadSessions];
    if tabs_changed || draft_changed {
        effects.push(Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        ))));
    }
    effects
}
