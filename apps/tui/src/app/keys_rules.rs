//! 权限规则页键位处理。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keys_panels::active_session_id;
use super::modal::Overlay;
use super::state::AppState;

/// 处理权限规则页按键：上下选择、删除规则并写回会话配置、Esc 关闭。
pub fn handle_rules(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let count = state.permission_rules.len();
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Char('d') | KeyCode::Delete => {
            let Some(session_id) = active_session_id(state) else {
                return Vec::new();
            };
            if selected >= state.permission_rules.len() {
                return Vec::new();
            }
            let mut rules = state.permission_rules.clone();
            rules.remove(selected);
            state.permission_rules = rules.clone();
            state.overlay = Some(Overlay::Rules { selected });
            return vec![Effect::Extra(EffectExt::SavePermissionRules {
                session_id,
                rules: serde_json::Value::Array(rules),
            })];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Rules { selected });
    Vec::new()
}
