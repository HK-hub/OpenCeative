//! 删除会话确认浮层键位：仅 `y`/`Y` 发送删除副作用。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::modal::{DeleteConfirm, Overlay};
use super::state::AppState;

/// 处理删除确认按键。
pub fn handle_delete_confirm(
    state: &mut AppState,
    key: KeyEvent,
    confirm: DeleteConfirm,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Char('y' | 'Y') => {
            state.overlay = None;
            let Some(lease_epoch) = super::keys_panels::lease_or_notice(state) else {
                return Vec::new();
            };
            vec![Effect::DeleteSession {
                session_id: confirm.session_id,
                lease_epoch,
            }]
        }
        KeyCode::Esc | KeyCode::Enter | KeyCode::Char('n' | 'N' | 'q') => {
            state.overlay = None;
            Vec::new()
        }
        _ => {
            state.overlay = Some(Overlay::DeleteConfirm(confirm));
            Vec::new()
        }
    }
}
