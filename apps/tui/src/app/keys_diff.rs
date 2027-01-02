//! 工作区差异查看器（`/diff`）键位：滚动、首尾跳转与关闭。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::modal::{DiffTab, DiffView, Overlay};
use super::state::AppState;

/// 翻页步长（行）。
const PAGE_STEP: usize = 10;

/// 处理差异查看器按键。
pub fn handle_diff(state: &mut AppState, key: KeyEvent, mut view: DiffView) -> Vec<Effect> {
    let max_scroll = view.effective_line_count().saturating_sub(1);
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up | KeyCode::Char('k') => view.scroll = view.scroll.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => {
            view.scroll = (view.scroll + 1).min(max_scroll);
        }
        KeyCode::PageUp => view.scroll = view.scroll.saturating_sub(PAGE_STEP),
        KeyCode::PageDown => view.scroll = (view.scroll + PAGE_STEP).min(max_scroll),
        KeyCode::Home | KeyCode::Char('g') => view.scroll = 0,
        KeyCode::End | KeyCode::Char('G') => view.scroll = max_scroll,
        KeyCode::Tab => view.select_tab(view.tab.next()),
        KeyCode::BackTab => view.select_tab(view.tab.previous()),
        KeyCode::Char('1') => view.select_tab(DiffTab::Staged),
        KeyCode::Char('2') => view.select_tab(DiffTab::Unstaged),
        KeyCode::Char('3') => view.select_tab(DiffTab::Untracked),
        KeyCode::Char('n') => view.jump_file(1),
        KeyCode::Char('p') => view.jump_file(-1),
        KeyCode::Char('[') => view.jump_repo(-1),
        KeyCode::Char(']') => view.jump_repo(1),
        _ => {}
    }
    state.overlay = Some(Overlay::Diff(view));
    Vec::new()
}
