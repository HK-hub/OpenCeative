//! 核心 reducer 辅助：客户端事件应用、脏标记到副作用映射、tick/终端尺寸与对账同步。

use oc_client::{ClientEvent, ProjectionDirty};
use oc_protocol::EventKind;

use super::effect::Effect;
use super::state::{AppState, Overlay};
use crate::i18n::{Text, text};

pub(super) fn apply_client_event(state: &mut AppState, event: ClientEvent) -> Vec<Effect> {
    let mut effects = notification_effects(state, &event);
    let Some(active) = state.active.as_mut() else {
        return effects;
    };
    let session_id = active.session.id.clone();
    let dirty = active.projection.apply(event);
    effects.extend(apply_dirty(&session_id, dirty));
    let mut synced_additional_dirs = None;
    if let Some(projected) = active.projection.session.clone() {
        active.sync_session(projected);
        if dirty.session {
            synced_additional_dirs = Some(active.session.additional_dirs.clone());
        }
    }
    if let Some(additional_dirs) = synced_additional_dirs {
        state.additional_dirs = additional_dirs;
    }
    effects
}

/// 回合结束、失败与待处理审批/提问时产生桌面通知副作用。
///
/// 通知只在本地的 `notifications` 开关开启时产生；主循环再按终端
/// OSC 能力降级输出，因此这里不判断终端能力。
fn notification_effects(state: &AppState, event: &ClientEvent) -> Vec<Effect> {
    if !state.settings.notifications {
        return Vec::new();
    }
    let ClientEvent::Persistent(event) = event else {
        return Vec::new();
    };
    let body_key = match event.kind {
        EventKind::TurnCompleted => Text::NotifyTurnCompleted,
        EventKind::TurnFailed => Text::NotifyTurnFailed,
        EventKind::ApprovalRequested => Text::NotifyApprovalPending,
        EventKind::QuestionRequested => Text::NotifyQuestionPending,
        _ => return Vec::new(),
    };
    vec![Effect::Extra(super::effect_extra::EffectExt::Notify {
        title: text(state.locale, Text::AppTitle).to_owned(),
        body: text(state.locale, body_key).to_owned(),
    })]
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
    let mut effects = super::drafts::on_tick(state);
    if !matches!(state.overlay, Some(Overlay::Terminal)) {
        return effects;
    }
    let Some(tab) = state.terminal.current() else {
        return effects;
    };
    if !tab.is_running() {
        return effects;
    }
    effects.push(super::update_extra::read_terminal_effect(
        tab.id(),
        tab.cursor,
    ));
    effects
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
