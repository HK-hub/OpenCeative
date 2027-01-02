//! Hook 配置浮层（`/hooks`）键位：选择、进入编辑与关闭。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::modal::{HooksView, Overlay, PromptPurpose, PromptState};
use super::state::AppState;
use crate::i18n::Text;

/// 处理 Hook 配置浮层按键。
pub fn handle_hooks(state: &mut AppState, key: KeyEvent, mut view: HooksView) -> Vec<Effect> {
    let count = view.entries.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up | KeyCode::Char('k') => view.selected = view.selected.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => {
            view.selected = (view.selected + 1).min(count.saturating_sub(1));
        }
        KeyCode::Enter | KeyCode::Char('e') => {
            if let Some(entry) = view.current() {
                state.overlay = Some(Overlay::Prompt(PromptState::new(
                    PromptPurpose::EditConfigValue {
                        key: entry.key.clone(),
                    },
                    Text::HooksTitle,
                    entry.value.clone(),
                )));
                return Vec::new();
            }
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Hooks(view));
    Vec::new()
}
