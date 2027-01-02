//! 输入历史搜索浮层（Ctrl+R）：按子串过滤历史并回填输入框。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::effect::Effect;
use super::modal::Overlay;
use super::state::AppState;

/// 打开空查询的历史搜索面板。
pub fn open(state: &mut AppState) -> Vec<Effect> {
    let matches = filter_history(&state.composer.history, "");
    state.overlay = Some(Overlay::HistorySearch {
        query: String::new(),
        matches,
        selected: 0,
    });
    Vec::new()
}

/// 处理历史搜索浮层按键。
pub fn handle_history_search(
    state: &mut AppState,
    key: KeyEvent,
    mut query: String,
    mut matches: Vec<usize>,
    mut selected: usize,
) -> Vec<Effect> {
    if key.code == KeyCode::Char('r') && key.modifiers.contains(KeyModifiers::CONTROL) {
        if !matches.is_empty() {
            selected = (selected + 1) % matches.len();
        }
        state.overlay = Some(Overlay::HistorySearch {
            query,
            matches,
            selected,
        });
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Enter => {
            if let Some(index) = matches.get(selected)
                && let Some(text) = state.composer.history.get(*index).cloned()
            {
                state.composer.set_text(text);
                state.overlay = None;
            }
            return Vec::new();
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => {
            if !matches.is_empty() {
                selected = (selected + 1) % matches.len();
            }
        }
        KeyCode::Backspace => {
            query.pop();
            matches = filter_history(&state.composer.history, &query);
            selected = 0;
        }
        KeyCode::Char(character)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            query.push(character);
            matches = filter_history(&state.composer.history, &query);
            selected = 0;
        }
        _ => {}
    }
    state.overlay = Some(Overlay::HistorySearch {
        query,
        matches,
        selected,
    });
    Vec::new()
}

/// 过滤历史下标：最新记录在前，大小写不敏感子串匹配。
fn filter_history(history: &[String], query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    history
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, entry)| query.is_empty() || entry.to_lowercase().contains(&query))
        .map(|(index, _)| index)
        .collect()
}
