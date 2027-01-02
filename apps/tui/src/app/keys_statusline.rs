//! 状态栏条目选择器键位：启用/停用、调整顺序、恢复默认与保存。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::modal::Overlay;
use super::state::AppState;
use super::status_line::{StatusItem, default_items};
use crate::i18n::Text;

/// 处理状态栏选择器按键。
pub fn handle_statusline(
    state: &mut AppState,
    key: KeyEvent,
    mut items: Vec<StatusItem>,
    mut selected: usize,
) -> Vec<Effect> {
    let count = StatusItem::ALL.len();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up => {
            selected = if selected == 0 {
                count - 1
            } else {
                selected - 1
            }
        }
        KeyCode::Down => selected = (selected + 1) % count,
        KeyCode::Char(' ') => {
            if let Some(item) = StatusItem::ALL.get(selected) {
                toggle_item(&mut items, *item);
            }
        }
        KeyCode::Char('J') => move_item(&mut items, selected, true),
        KeyCode::Char('K') => move_item(&mut items, selected, false),
        KeyCode::Char('d') => {
            items = default_items();
            state.set_notice(Text::StatuslineReset);
        }
        KeyCode::Enter => {
            state.settings.status_line = items.iter().map(|item| item.id().to_owned()).collect();
            state.overlay = None;
            state.set_notice(Text::StatuslineSaved);
            return vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
                state.settings.clone(),
            )))];
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Statusline { items, selected });
    Vec::new()
}

/// 切换条目启用状态（启用时追加到末尾，保持既有顺序）。
fn toggle_item(items: &mut Vec<StatusItem>, item: StatusItem) {
    if let Some(index) = items.iter().position(|candidate| *candidate == item) {
        items.remove(index);
    } else {
        items.push(item);
    }
}

/// 在启用列表内下移/上移指定条目。
fn move_item(items: &mut [StatusItem], selected: usize, down: bool) {
    let Some(item) = StatusItem::ALL.get(selected) else {
        return;
    };
    let Some(index) = items.iter().position(|candidate| candidate == item) else {
        return;
    };
    let target = if down {
        index + 1
    } else {
        index.saturating_sub(1)
    };
    if target >= items.len() || target == index {
        return;
    }
    items.swap(index, target);
}
