//! 主键盘处理：全局快捷键与输入框编辑/补全/提交。

use super::commands::COMMANDS;
use super::completion_accept::accept_completion;
use super::event::Effect;
use super::keys_extra::handle_action;
use super::keys_overlay::handle_overlay_key;
use super::state::{AppState, CompletionItem, CompletionKind, CompletionState};
use crate::i18n::Text;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 处理一次按键，返回副作用。
pub fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if state.overlay.is_some() {
        return handle_overlay_key(state, key);
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::PageUp => return super::tabs::previous(state),
            KeyCode::PageDown => return super::tabs::next(state),
            _ => {}
        }
    }
    if key.modifiers.contains(KeyModifiers::ALT)
        && let KeyCode::Char(character @ '1'..='9') = key.code
    {
        let index = (character as u8 - b'1') as usize;
        return super::tabs::select_index(state, index);
    }
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && let Some(effects) = handle_control_key(state, key.code)
    {
        return effects;
    }
    if key.modifiers.contains(KeyModifiers::ALT)
        && let Some(effects) = handle_alt_key(state, key.code)
    {
        return effects;
    }
    if let Some(action) = state.keymap.action_for(&key) {
        return handle_action(state, action);
    }
    if state.settings.vim_mode
        && super::vim::handle_vim_key(&mut state.composer, &mut state.vim, key)
    {
        return Vec::new();
    }
    state.quit_pending = false;
    match key.code {
        KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            state.composer.insert_newline();
            refresh_completion(state).into_iter().collect()
        }
        KeyCode::Enter
            if key
                .modifiers
                .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) =>
        {
            state.composer.insert_newline();
            refresh_completion(state).into_iter().collect()
        }
        KeyCode::Enter => {
            if let Some(effects) = accept_completion(state) {
                return effects;
            }
            super::commands_exec::submit_composer(state)
        }
        KeyCode::Tab => accept_completion(state).unwrap_or_default(),
        KeyCode::Esc => {
            if state.composer.completion.is_some() {
                state.composer.completion = None;
                return Vec::new();
            }
            if let Some(effects) = super::shell::cancel_active_shell(state) {
                return effects;
            }
            cancel_active_turn(state)
        }
        KeyCode::Char(character) if key.modifiers == KeyModifiers::NONE => {
            state.composer.insert_str(&character.to_string());
            refresh_completion(state).into_iter().collect()
        }
        KeyCode::Char(character) if key.modifiers == KeyModifiers::SHIFT => {
            state.composer.insert_str(&character.to_string());
            refresh_completion(state).into_iter().collect()
        }
        KeyCode::Backspace => {
            state.composer.backspace();
            refresh_completion(state).into_iter().collect()
        }
        KeyCode::Delete => {
            state.composer.delete();
            Vec::new()
        }
        KeyCode::Left => {
            state.composer.move_left();
            state.composer.completion = None;
            Vec::new()
        }
        KeyCode::Right => {
            state.composer.move_right();
            state.composer.completion = None;
            Vec::new()
        }
        KeyCode::Home => {
            state.composer.move_line_start();
            Vec::new()
        }
        KeyCode::End => {
            state.composer.move_line_end();
            Vec::new()
        }
        KeyCode::Up => {
            if move_completion(state, false) {
                return Vec::new();
            }
            navigate_history(state, true);
            Vec::new()
        }
        KeyCode::Down => {
            if move_completion(state, true) {
                return Vec::new();
            }
            navigate_history(state, false);
            Vec::new()
        }
        KeyCode::PageUp => {
            state.transcript_scroll = state.transcript_scroll.saturating_add(10);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.transcript_scroll = state.transcript_scroll.saturating_sub(10);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_control_key(state: &mut AppState, code: KeyCode) -> Option<Vec<Effect>> {
    match code {
        KeyCode::Char('c') => {
            if !state.composer.text.is_empty() {
                state.composer.clear();
                let mut effects = Vec::new();
                if super::drafts::clear_current_draft(state) {
                    effects.push(Effect::Extra(super::effect_extra::EffectExt::SaveSettings(
                        Box::new(state.settings.clone()),
                    )));
                }
                return Some(effects);
            }
            if let Some(effects) = super::shell::cancel_active_shell(state) {
                return Some(effects);
            }
            if state.active.as_ref().is_some_and(|active| active.is_busy()) {
                return Some(cancel_active_turn(state));
            }
            if state.quit_pending {
                state.should_quit = true;
                return Some(vec![Effect::Shutdown]);
            }
            state.quit_pending = true;
            state.set_notice(Text::NoticeQuitConfirm);
            Some(Vec::new())
        }
        KeyCode::Char('d') => {
            if state.composer.text.is_empty() {
                state.should_quit = true;
                Some(vec![Effect::Shutdown])
            } else {
                state.composer.delete();
                Some(Vec::new())
            }
        }
        KeyCode::Char('k') => {
            state.composer.kill_to_line_end();
            Some(Vec::new())
        }
        KeyCode::Char('u') => {
            state.composer.kill_to_line_start();
            Some(Vec::new())
        }
        KeyCode::Char('w') => {
            state.composer.kill_word_backward();
            Some(Vec::new())
        }
        KeyCode::Char('y') => {
            state.composer.yank();
            Some(Vec::new())
        }
        KeyCode::Char('z') | KeyCode::Char('/') => {
            state.composer.undo();
            Some(Vec::new())
        }
        KeyCode::Char('a') => {
            state.composer.move_line_start();
            Some(Vec::new())
        }
        KeyCode::Char('e') => {
            state.composer.move_line_end();
            Some(Vec::new())
        }
        _ => None,
    }
}

/// Alt 组合键：按词移动、删除后词与 yank-pop。
fn handle_alt_key(state: &mut AppState, code: KeyCode) -> Option<Vec<Effect>> {
    match code {
        KeyCode::Char('b') | KeyCode::Left => {
            state.composer.move_word_backward();
            Some(Vec::new())
        }
        KeyCode::Char('f') | KeyCode::Right => {
            state.composer.move_word_forward();
            Some(Vec::new())
        }
        KeyCode::Char('d') => {
            state.composer.delete_word_forward();
            Some(Vec::new())
        }
        KeyCode::Char('y') => {
            state.composer.yank_pop();
            Some(Vec::new())
        }
        KeyCode::Backspace => {
            state.composer.kill_word_backward();
            Some(Vec::new())
        }
        _ => None,
    }
}

fn cancel_active_turn(state: &mut AppState) -> Vec<Effect> {
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    if !active.is_busy() {
        return Vec::new();
    }
    let Some(lease_epoch) = active.lease_epoch() else {
        state.set_notice(Text::NoticeReadOnlyCancel);
        return Vec::new();
    };
    vec![Effect::CancelTurn {
        session_id: active.session.id.clone(),
        lease_epoch,
    }]
}

fn move_completion(state: &mut AppState, down: bool) -> bool {
    let Some(completion) = state.composer.completion.as_mut() else {
        return false;
    };
    if completion.items.is_empty() {
        return false;
    }
    if down {
        completion.selected = (completion.selected + 1) % completion.items.len();
    } else {
        completion.selected = if completion.selected == 0 {
            completion.items.len() - 1
        } else {
            completion.selected - 1
        };
    }
    true
}

fn navigate_history(state: &mut AppState, up: bool) {
    if state.composer.history.is_empty() {
        return;
    }
    if up {
        let index = match state.composer.history_index {
            Some(index) => index.saturating_sub(1),
            None => {
                state.composer.history_draft = state.composer.text.clone();
                state.composer.history.len() - 1
            }
        };
        state.composer.history_index = Some(index);
        let text = state.composer.history[index].clone();
        state.composer.text = text;
        state.composer.cursor = state.composer.text.chars().count();
    } else if let Some(index) = state.composer.history_index {
        if index + 1 < state.composer.history.len() {
            let next = index + 1;
            state.composer.history_index = Some(next);
            state.composer.text = state.composer.history[next].clone();
        } else {
            state.composer.history_index = None;
            state.composer.text = state.composer.history_draft.clone();
        }
        state.composer.cursor = state.composer.text.chars().count();
    }
    state.composer.completion = None;
}

/// 按当前输入与光标刷新补全弹层；`@` 查询变化时返回文件搜索副作用。
pub fn refresh_completion(state: &mut AppState) -> Option<Effect> {
    let chars: Vec<char> = state.composer.text.chars().collect();
    let cursor = state.composer.cursor.min(chars.len());
    let mut start = cursor;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    let token: String = chars[start..cursor].iter().collect();
    let Some(first) = token.chars().next() else {
        state.composer.completion = None;
        return None;
    };
    match first {
        '/' if start == 0 => {
            let query = &token[1..];
            let items: Vec<CompletionItem> =
                super::fuzzy::fuzzy_filter(query, COMMANDS, |command| command.name.to_owned())
                    .into_iter()
                    .map(|command| CompletionItem {
                        label: format!("/{}", command.name),
                        detail: command.description(state.locale).to_owned(),
                        insert: format!("/{}", command.name),
                    })
                    .collect();
            set_completion(state, CompletionKind::Command, start, items, false);
            None
        }
        '$' => {
            let query = &token[1..];
            let skills = state
                .active
                .as_ref()
                .map(|active| active.skills.clone())
                .unwrap_or_default();
            let items: Vec<CompletionItem> =
                super::fuzzy::fuzzy_filter(query, &skills, |skill| skill.name.clone())
                    .into_iter()
                    .map(|skill| CompletionItem {
                        label: format!("${}", skill.name),
                        detail: skill.description.clone(),
                        insert: format!("${}", skill.name),
                    })
                    .collect();
            set_completion(state, CompletionKind::Skill, start, items, false);
            None
        }
        '@' => {
            let Some(active) = state.active.as_ref() else {
                state.composer.completion = None;
                return None;
            };
            let session_id = active.session.id.clone();
            let query = token[1..].to_owned();
            let items = super::frecency::file_completion_items(state, &query);
            set_completion(state, CompletionKind::File, start, items, true);
            if state.file_search.query != query {
                state.file_search.query = query.clone();
                return Some(Effect::SearchFiles { session_id, query });
            }
            None
        }
        _ => {
            state.composer.completion = None;
            None
        }
    }
}

fn set_completion(
    state: &mut AppState,
    kind: CompletionKind,
    trigger_index: usize,
    items: Vec<CompletionItem>,
    loading: bool,
) {
    if items.is_empty() && !loading {
        state.composer.completion = None;
        return;
    }
    state.composer.completion = Some(CompletionState {
        kind,
        trigger_index,
        items,
        selected: 0,
        loading,
    });
}
