//! 消息级回溯键位：浏览历史用户消息并以选中消息为边界分叉会话。
//!
//! 与 `/rewind`（检查点）互补：检查点回退对话+文件状态，
//! 回溯只重开对话分支并把原文放回输入框，便于改写后重新提问。

use crossterm::event::{KeyCode, KeyEvent};
use oc_client::TranscriptItem;

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_panels::{active_session_id, lease_or_notice};
use super::overlay_state::Overlay;
use super::state::AppState;
use crate::i18n::Text;

/// 可回溯的用户消息（消息标识 + 文本）。
pub fn user_messages(state: &AppState) -> Vec<(String, String)> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    active
        .projection
        .transcript
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::User { id, content, .. } => Some((id.clone(), content.clone())),
            _ => None,
        })
        .collect()
}

/// 处理回溯浮层按键。
pub fn handle_backtrack(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let messages = user_messages(state);
    let count = messages.len();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Enter => return fork_from(state, selected, false),
        KeyCode::Char('f') => return fork_from(state, selected, true),
        _ => {}
    }
    state.overlay = Some(Overlay::Backtrack { selected });
    Vec::new()
}

/// 以选中消息为边界分叉，并把原文放回输入框。
fn fork_from(state: &mut AppState, selected: usize, restore_files: bool) -> Vec<Effect> {
    let Some((message_id, content)) = user_messages(state).into_iter().nth(selected) else {
        return Vec::new();
    };
    let Some(session_id) = active_session_id(state) else {
        state.set_notice(Text::NoticeNoActiveSession);
        return Vec::new();
    };
    let Some(lease_epoch) = lease_or_notice(state) else {
        return Vec::new();
    };
    state.composer.set_text(content);
    state.overlay = None;
    state.set_notice(Text::NoticeBacktrackForked);
    vec![Effect::Extra(EffectExt::ForkAtMessage {
        session_id,
        lease_epoch,
        message_id,
        restore_files,
    })]
}
