//! 会话标签页切换与关闭：所有切换都走真实 `OpenSession` 重载。

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::state::AppState;

/// 切换到指定会话：释放当前 controller、保存草稿并重新打开会话。
pub fn switch(state: &mut AppState, session_id: &str) -> Vec<Effect> {
    if state
        .active
        .as_ref()
        .is_some_and(|active| active.session.id == session_id)
    {
        return Vec::new();
    }
    let mut effects = Vec::new();
    if super::drafts::save_current_draft(state) {
        effects.push(Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        ))));
    }
    if let Some(active) = state.active.as_ref()
        && let Some(epoch) = active.lease_epoch()
    {
        effects.push(Effect::ReleaseController {
            session_id: active.session.id.clone(),
            lease_epoch: epoch,
        });
    }
    state.composer.reset_for_session();
    effects.push(Effect::OpenSession {
        session_id: session_id.to_owned(),
        after_seq: 0,
    });
    effects
}

/// 切换到下一个已打开标签页。
pub fn next(state: &mut AppState) -> Vec<Effect> {
    step(state, 1)
}

/// 切换到上一个已打开标签页。
pub fn previous(state: &mut AppState) -> Vec<Effect> {
    step(state, -1)
}

/// 按标签下标切换（`Alt+1..9`）。
pub fn select_index(state: &mut AppState, index: usize) -> Vec<Effect> {
    let Some(session_id) = state.tabs.get(index).cloned() else {
        return Vec::new();
    };
    switch(state, &session_id)
}

/// 关闭当前标签页：优先切换到相邻标签，保留原会话草稿。
pub fn close_current(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let active_id = active.session.id.clone();
    let Some(position) = state.tabs.iter().position(|id| id == &active_id) else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    if state.remove_tab(&active_id) {
        effects.push(Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        ))));
    }
    if state.tabs.is_empty() {
        return effects;
    }
    let target = state
        .tabs
        .get(position.min(state.tabs.len().saturating_sub(1)))
        .cloned();
    if let Some(target) = target {
        effects.extend(switch(state, &target));
    }
    effects
}

fn step(state: &mut AppState, direction: isize) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let active_id = active.session.id.clone();
    let Some(position) = state.tabs.iter().position(|id| id == &active_id) else {
        return Vec::new();
    };
    let count = state.tabs.len();
    if count < 2 {
        return Vec::new();
    }
    let next = if direction > 0 {
        (position + 1) % count
    } else {
        (position + count - 1) % count
    };
    let target = state.tabs[next].clone();
    switch(state, &target)
}
