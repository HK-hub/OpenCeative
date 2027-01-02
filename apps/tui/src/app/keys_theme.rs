//! 主题选择器浮层键位处理。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::modal::Overlay;
use super::state::AppState;
use crate::i18n::{LocalizedText, Text};
use crate::theme::ThemeMode;

/// 处理主题选择器按键：上下选择、Enter 应用并持久化、Esc 关闭。
pub fn handle_theme_picker(
    state: &mut AppState,
    key: KeyEvent,
    mut selected: usize,
) -> Vec<Effect> {
    let count = ThemeMode::ALL.len();
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => selected = (selected + 1).min(count - 1),
        KeyCode::Enter => {
            let theme = ThemeMode::ALL[selected.min(count - 1)];
            state.apply_theme(theme);
            state.overlay = None;
            state.set_notice(LocalizedText::with_literal(
                Text::NoticeThemeApplied,
                theme.name(),
            ));
            return vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
                state.settings.clone(),
            )))];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::ThemePicker { selected });
    Vec::new()
}
