//! 输入框撤销、kill-ring 与按词编辑动作。
//!
//! 与 `composer` 分离的原因：编辑动作只依赖输入框状态本身，
//! 独立文件可保证单职责并让撤销/kill 语义可单独测试。

use super::composer::{ComposerSnapshot, ComposerState, EditKind, char_to_byte};

impl ComposerState {
    /// 记录撤销点；与上一次同类编辑连续时合并（不新增快照）。
    pub(super) fn begin_edit(&mut self, kind: EditKind) {
        let continuous = matches!(
            (self.streak, kind),
            (Some(EditKind::Typing), EditKind::Typing)
                | (Some(EditKind::Deleting), EditKind::Deleting)
                | (Some(EditKind::Kill), EditKind::Kill)
        );
        if !continuous {
            self.undo.push(self.snapshot());
        }
        self.streak = Some(kind);
        if kind != EditKind::Yank {
            self.yank_span = None;
        }
    }

    /// 当前快照。
    pub fn snapshot(&self) -> ComposerSnapshot {
        ComposerSnapshot {
            text: self.text.clone(),
            cursor: self.cursor,
        }
    }

    /// 撤销最近一次编辑（恢复文本与光标）。
    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.text = snapshot.text;
        self.cursor = snapshot.cursor.min(self.text.chars().count());
        self.streak = None;
        self.yank_span = None;
        self.completion = None;
        true
    }

    /// kill 到行尾（`ctrl+k`）。
    pub fn kill_to_line_end(&mut self) -> bool {
        let chars: Vec<char> = self.text.chars().collect();
        let mut end = self.cursor.min(chars.len());
        while end < chars.len() && chars[end] != '\n' {
            end += 1;
        }
        self.kill_range(self.cursor, end, false, false)
    }

    /// kill 到行首（`ctrl+u`）。
    pub fn kill_to_line_start(&mut self) -> bool {
        let chars: Vec<char> = self.text.chars().collect();
        let mut start = self.cursor.min(chars.len());
        while start > 0 && chars[start - 1] != '\n' {
            start -= 1;
        }
        self.kill_range(start, self.cursor, true, false)
    }

    /// kill 前一个单词（`ctrl+w`）。
    pub fn kill_word_backward(&mut self) -> bool {
        let chars: Vec<char> = self.text.chars().collect();
        let mut start = self.cursor.min(chars.len());
        while start > 0 && chars[start - 1].is_whitespace() {
            start -= 1;
        }
        while start > 0 && !chars[start - 1].is_whitespace() {
            start -= 1;
        }
        self.kill_range(start, self.cursor, true, false)
    }

    /// 删除光标后的一个单词（`alt+d`）。
    pub fn delete_word_forward(&mut self) -> bool {
        let chars: Vec<char> = self.text.chars().collect();
        let mut end = self.cursor.min(chars.len());
        while end < chars.len() && chars[end].is_whitespace() {
            end += 1;
        }
        while end < chars.len() && !chars[end].is_whitespace() {
            end += 1;
        }
        self.kill_range(self.cursor, end, false, true)
    }

    /// yank 最近一条 kill（`ctrl+y`）。
    pub fn yank(&mut self) -> bool {
        let Some(entry) = self.kill_ring.peek().map(str::to_owned) else {
            return false;
        };
        self.kill_ring.reset_rotation();
        self.insert_yank(&entry)
    }

    /// yank-pop：用更旧的一条替换上一次 yank 的内容。
    pub fn yank_pop(&mut self) -> bool {
        let Some((start, end)) = self.yank_span else {
            return false;
        };
        let Some(entry) = self.kill_ring.rotate().map(str::to_owned) else {
            return false;
        };
        let start_byte = char_to_byte(&self.text, start);
        let end_byte = char_to_byte(&self.text, end.min(self.text.chars().count()));
        self.text.replace_range(start_byte..end_byte, "");
        self.cursor = start;
        self.insert_raw(&entry);
        self.yank_span = Some((start, start + entry.chars().count()));
        true
    }

    fn insert_yank(&mut self, entry: &str) -> bool {
        if entry.is_empty() {
            return false;
        }
        self.begin_edit(EditKind::Yank);
        let start = self.cursor;
        self.insert_raw(entry);
        self.yank_span = Some((start, start + entry.chars().count()));
        true
    }

    /// 删除 `[start, end)` 字符区间并写入 kill-ring。
    fn kill_range(&mut self, start: usize, end: usize, prepend: bool, accumulate: bool) -> bool {
        let count = self.text.chars().count();
        let start = start.min(count);
        let end = end.min(count);
        if start >= end {
            return false;
        }
        self.begin_edit(EditKind::Kill);
        let killed: String = self.text.chars().skip(start).take(end - start).collect();
        let start_byte = char_to_byte(&self.text, start);
        let end_byte = char_to_byte(&self.text, end);
        self.text.replace_range(start_byte..end_byte, "");
        self.cursor = start;
        self.kill_ring.push(&killed, prepend, accumulate);
        true
    }
}
