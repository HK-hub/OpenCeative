//! 会话草稿自动恢复：按 tick 节流落盘，切换/删除会话时同步清理。

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::state::AppState;

/// 草稿自动保存的 tick 间隔（默认 250ms × 8 ≈ 2s）。
const DRAFT_SAVE_INTERVAL_TICKS: u8 = 8;

/// 定时 tick 检查草稿脏状态；只在内容变化时返回持久化副作用。
pub(super) fn on_tick(state: &mut AppState) -> Vec<Effect> {
    state.draft_tick = state.draft_tick.wrapping_add(1);
    if !state.draft_tick.is_multiple_of(DRAFT_SAVE_INTERVAL_TICKS) {
        return Vec::new();
    }
    if save_current_draft(state) {
        vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        )))]
    } else {
        Vec::new()
    }
}

/// 把当前输入写入当前会话草稿；返回设置是否变化。
pub(super) fn save_current_draft(state: &mut AppState) -> bool {
    let Some(session_id) = state
        .active
        .as_ref()
        .map(|active| active.session.id.clone())
    else {
        return false;
    };
    let text = state.composer.text.clone();
    state.settings.set_session_draft(&session_id, &text)
}

/// 会话加载后回填草稿；仅在输入框为空时写入，避免覆盖用户新输入。
pub(super) fn load_for_session(state: &mut AppState, session_id: &str) {
    if !state.composer.text.is_empty() {
        return;
    }
    let Some(draft) = state.settings.session_draft(session_id).map(str::to_owned) else {
        return;
    };
    if !draft.is_empty() {
        state.composer.set_text(draft);
    }
}

/// 提交或清空输入后删除当前会话草稿；返回设置是否变化。
pub(super) fn clear_current_draft(state: &mut AppState) -> bool {
    let Some(session_id) = state
        .active
        .as_ref()
        .map(|active| active.session.id.clone())
    else {
        return false;
    };
    state.settings.clear_session_draft(&session_id)
}

/// 删除指定会话草稿（会话删除/关闭）。
pub(super) fn remove_for_session(state: &mut AppState, session_id: &str) -> bool {
    state.settings.clear_session_draft(session_id)
}
