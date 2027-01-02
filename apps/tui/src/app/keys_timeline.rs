//! 时间线浮层（`/timeline`）键位：浏览转录条目并跳转到对应位置。

use crossterm::event::{KeyCode, KeyEvent};

use super::effect::Effect;
use super::modal::Overlay;
use super::state::AppState;

/// 处理时间线按键。
pub fn handle_timeline(state: &mut AppState, key: KeyEvent, mut selected: usize) -> Vec<Effect> {
    let count = state
        .active
        .as_ref()
        .map(|active| active.projection.transcript.len())
        .unwrap_or(0);
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => {
            selected = (selected + 1).min(count.saturating_sub(1))
        }
        KeyCode::Enter => {
            if selected < count {
                state.transcript_jump = Some(selected);
                state.transcript_scroll = 0;
            }
            state.overlay = None;
            return Vec::new();
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Timeline { selected });
    Vec::new()
}
