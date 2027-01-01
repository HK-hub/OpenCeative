//! 核心 reducer 辅助：客户端事件应用、脏标记到副作用映射、tick/终端尺寸与对账同步。

use oc_client::{ClientEvent, ProjectionDirty};

use super::effect::Effect;
use super::state::{AppState, Overlay};

pub(super) fn apply_client_event(state: &mut AppState, event: ClientEvent) -> Vec<Effect> {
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

pub(super) fn apply_dirty(session_id: &str, dirty: ProjectionDirty) -> Vec<Effect> {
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
    if dirty.inbox {
        effects.push(Effect::Extra(super::effect_extra::EffectExt::LoadInbox(
            session_id.to_owned(),
        )));
    }
    if dirty.todos || dirty.goal {
        effects.push(Effect::Extra(super::effect_extra::EffectExt::LoadPanels(
            session_id.to_owned(),
        )));
    }
    effects
}

/// 定时 tick：推进动画计数并在终端面板可见时轮询输出。
pub(super) fn on_tick(state: &mut AppState) -> Vec<Effect> {
    if !state.settings.reduced_motion {
        state.animation_frame = state.animation_frame.wrapping_add(1);
    }
    if !matches!(state.overlay, Some(Overlay::Terminal)) {
        return Vec::new();
    }
    let Some(tab) = state.terminal.current() else {
        return Vec::new();
    };
    if !tab.is_running() {
        return Vec::new();
    }
    vec![super::update_extra::read_terminal_effect(
        tab.id(),
        tab.cursor,
    )]
}

/// 终端尺寸变化时同步终端会话尺寸。
pub(super) fn resize_terminal_if_visible(state: &AppState) -> Vec<Effect> {
    if !matches!(state.overlay, Some(Overlay::Terminal)) {
        return Vec::new();
    }
    let Some(tab) = state.terminal.current() else {
        return Vec::new();
    };
    let Some((cols, rows)) = state.terminal.view_size.get() else {
        return Vec::new();
    };
    if tab.session.cols == cols && tab.session.rows == rows {
        return Vec::new();
    }
    vec![Effect::Extra(
        super::effect_extra::EffectExt::TerminalResize {
            terminal_id: tab.id().to_owned(),
            cols,
            rows,
        },
    )]
}

pub(super) fn sync_approvals(state: &mut AppState, approvals: Vec<oc_protocol::ApprovalRequest>) {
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

pub(super) fn sync_questions(state: &mut AppState, questions: Vec<oc_protocol::PendingQuestion>) {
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

pub(super) fn normalize_paste(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
