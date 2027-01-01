//! vim 模式输入框：Normal / Insert 两态与常用移动/删除动作。
//!
//! 仅在本地设置 `vim_mode = true` 时启用；Esc 从 Insert 进入 Normal，
//! Normal 下 `i/a/I/A/o` 回到 Insert，`h/l/j/k/0/$/w/b/x/dd/D` 执行编辑动作。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::composer::ComposerState;

/// vim 输入模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VimMode {
    /// 插入模式（默认，与普通输入框一致）。
    #[default]
    Insert,
    /// 普通模式（仅移动与编辑命令）。
    Normal,
}

/// vim 状态。
#[derive(Debug, Clone, Default)]
pub struct VimState {
    /// 当前模式。
    pub mode: VimMode,
    /// 待完成的复合命令首键（如 `d` 等待第二个 `d`）。
    pub pending: Option<char>,
}

impl VimState {
    /// 重置为插入模式（切换会话/清空输入时调用）。
    pub fn reset(&mut self) {
        self.mode = VimMode::Insert;
        self.pending = None;
    }
}

/// 处理 vim 模式下的按键；返回 `true` 表示按键已被消费。
pub fn handle_vim_key(composer: &mut ComposerState, vim: &mut VimState, key: KeyEvent) -> bool {
    match vim.mode {
        VimMode::Insert => handle_insert(composer, vim, key),
        VimMode::Normal => handle_normal(composer, vim, key),
    }
}

fn handle_insert(composer: &mut ComposerState, vim: &mut VimState, key: KeyEvent) -> bool {
    if key.code == KeyCode::Esc && key.modifiers == KeyModifiers::NONE {
        vim.mode = VimMode::Normal;
        vim.pending = None;
        if composer.cursor > 0 {
            composer.move_left();
        }
        return true;
    }
    false
}

fn handle_normal(composer: &mut ComposerState, vim: &mut VimState, key: KeyEvent) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        // Ctrl 组合键交回主键位处理（退出、面板切换等）。
        return false;
    }
    let KeyCode::Char(character) = key.code else {
        return handle_normal_special(composer, vim, key.code);
    };
    let pending = vim.pending.take();
    if let Some(prefix) = pending {
        return apply_operator(composer, vim, prefix, character);
    }
    match character {
        'i' => vim.mode = VimMode::Insert,
        'a' => {
            composer.move_right();
            vim.mode = VimMode::Insert;
        }
        'I' => {
            composer.move_line_start();
            vim.mode = VimMode::Insert;
        }
        'A' => {
            composer.move_line_end();
            vim.mode = VimMode::Insert;
        }
        'o' => {
            composer.move_line_end();
            composer.insert_newline();
            vim.mode = VimMode::Insert;
        }
        'h' | 'l' | '0' | '$' | 'w' | 'b' | 'x' | 'D' => {
            let _ = apply_operator(composer, vim, '\0', character);
        }
        'd' | 'c' => vim.pending = Some(character),
        'j' | 'k' => {}
        _ => {}
    }
    true
}

fn handle_normal_special(composer: &mut ComposerState, vim: &mut VimState, code: KeyCode) -> bool {
    match code {
        KeyCode::Left => composer.move_left(),
        KeyCode::Right => composer.move_right(),
        KeyCode::Home => composer.move_line_start(),
        KeyCode::End => composer.move_line_end(),
        KeyCode::Esc => {
            vim.pending = None;
            composer.completion = None;
        }
        _ => {}
    }
    true
}

fn apply_operator(
    composer: &mut ComposerState,
    vim: &mut VimState,
    prefix: char,
    character: char,
) -> bool {
    match (prefix, character) {
        ('d', 'd') => delete_current_line(composer),
        ('c', 'c') => {
            delete_current_line(composer);
            vim.mode = VimMode::Insert;
        }
        _ => match character {
            'h' => composer.move_left(),
            'l' => composer.move_right(),
            '0' => composer.move_line_start(),
            '$' => composer.move_line_end(),
            'w' => composer.move_word_forward(),
            'b' => composer.move_word_backward(),
            'x' => composer.delete(),
            'D' => delete_to_line_end(composer),
            _ => {}
        },
    }
    true
}

fn delete_current_line(composer: &mut ComposerState) {
    composer.move_line_start();
    let chars: Vec<char> = composer.text.chars().collect();
    let mut end = composer.cursor;
    while end < chars.len() && chars[end] != '\n' {
        end += 1;
    }
    if end < chars.len() {
        end += 1;
    }
    let start_byte = byte_index(&composer.text, composer.cursor);
    let end_byte = byte_index(&composer.text, end);
    composer
        .text
        .replace_range(start_byte..end_byte.min(composer.text.len()), "");
    composer.cursor = composer.cursor.min(composer.text.chars().count());
}

fn delete_to_line_end(composer: &mut ComposerState) {
    let chars: Vec<char> = composer.text.chars().collect();
    let mut end = composer.cursor;
    while end < chars.len() && chars[end] != '\n' {
        end += 1;
    }
    let start_byte = byte_index(&composer.text, composer.cursor);
    let end_byte = byte_index(&composer.text, end);
    composer
        .text
        .replace_range(start_byte..end_byte.min(composer.text.len()), "");
}

fn byte_index(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}
