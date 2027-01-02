//! 输入框与补全状态（字符级光标，CJK 安全）。

use oc_protocol::MessageAttachment;

use super::kill_ring::KillRing;
use super::undo::UndoStack;

/// 可撤销的输入框快照。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComposerSnapshot {
    /// 文本内容。
    pub text: String,
    /// 光标字符下标。
    pub cursor: usize,
}

/// 编辑类别：用于撤销合并（同类别连续编辑合并为一次撤销）与 kill 累积。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// 逐字符输入。
    Typing,
    /// 逐字符删除。
    Deleting,
    /// kill 类删除（可累积进 kill-ring）。
    Kill,
    /// yank 粘贴。
    Yank,
    /// 其他离散编辑（粘贴、清空、提交等），总是产生独立撤销点。
    Other,
}

/// 补全类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    /// `/` 命令补全。
    Command,
    /// `@` 文件补全。
    File,
    /// `$` 技能补全。
    Skill,
}

/// 单个补全项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// 展示标签。
    pub label: String,
    /// 次级说明。
    pub detail: String,
    /// 接受补全时插入的文本。
    pub insert: String,
}

/// 补全弹层状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionState {
    /// 补全类型。
    pub kind: CompletionKind,
    /// 触发字符在输入中的字符下标。
    pub trigger_index: usize,
    /// 候选项。
    pub items: Vec<CompletionItem>,
    /// 当前选中项。
    pub selected: usize,
    /// 是否正在加载（文件搜索）。
    pub loading: bool,
}

/// 输入框状态（字符级光标，CJK 安全）。
#[derive(Debug, Clone, Default)]
pub struct ComposerState {
    /// 当前文本。
    pub text: String,
    /// 光标字符下标（0..=字符数）。
    pub cursor: usize,
    /// 已发送历史。
    pub history: Vec<String>,
    /// 当前历史浏览位置。
    pub history_index: Option<usize>,
    /// 浏览历史前的草稿。
    pub history_draft: String,
    /// 补全弹层。
    pub completion: Option<CompletionState>,
    /// 待随下一条消息提交的附件。
    pub attachments: Vec<MessageAttachment>,
    /// 撤销栈。
    pub undo: UndoStack<ComposerSnapshot>,
    /// kill-ring。
    pub kill_ring: KillRing,
    /// 上一次 yank 插入的字符区间（用于 yank-pop 替换）。
    pub yank_span: Option<(usize, usize)>,
    /// 连续同类编辑标记。
    pub streak: Option<EditKind>,
}

impl ComposerState {
    /// 设置文本并把光标放到末尾。
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.begin_edit(EditKind::Other);
        self.text = text.into();
        self.cursor = self.text.chars().count();
        self.completion = None;
    }

    /// 清空输入与历史浏览状态（保留输入历史）。
    pub fn clear(&mut self) {
        self.begin_edit(EditKind::Other);
        self.text.clear();
        self.cursor = 0;
        self.history_index = None;
        self.history_draft.clear();
        self.completion = None;
        self.attachments.clear();
    }

    /// 切换会话时重置输入态：保留全局输入历史，清空局部编辑/附件/撤销上下文。
    pub fn reset_for_session(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.history_index = None;
        self.history_draft.clear();
        self.completion = None;
        self.attachments.clear();
        self.undo = UndoStack::default();
        self.kill_ring = KillRing::default();
        self.yank_span = None;
        self.streak = None;
    }

    /// 在光标处插入文本。
    pub fn insert_str(&mut self, value: &str) {
        let kind = if value.chars().count() == 1 && value != "\n" {
            EditKind::Typing
        } else {
            EditKind::Other
        };
        self.begin_edit(kind);
        self.insert_raw(value);
    }

    /// 在光标处插入文本且不记录撤销点（供 yank 等已记录快照的编辑复用）。
    pub(super) fn insert_raw(&mut self, value: &str) {
        let byte = char_to_byte(&self.text, self.cursor);
        self.text.insert_str(byte, value);
        self.cursor += value.chars().count();
    }

    /// 在光标处插入换行。
    pub fn insert_newline(&mut self) {
        self.insert_str("\n");
    }

    /// 删除光标前一个字符。
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.begin_edit(EditKind::Deleting);
        let end = char_to_byte(&self.text, self.cursor);
        let start = char_to_byte(&self.text, self.cursor - 1);
        self.text.replace_range(start..end, "");
        self.cursor -= 1;
    }

    /// 删除光标处字符。
    pub fn delete(&mut self) {
        let count = self.text.chars().count();
        if self.cursor >= count {
            return;
        }
        self.begin_edit(EditKind::Deleting);
        let start = char_to_byte(&self.text, self.cursor);
        let end = char_to_byte(&self.text, self.cursor + 1);
        self.text.replace_range(start..end, "");
    }

    /// 光标左移。
    pub fn move_left(&mut self) {
        self.streak = None;
        self.cursor = self.cursor.saturating_sub(1);
    }

    /// 光标右移。
    pub fn move_right(&mut self) {
        self.streak = None;
        let count = self.text.chars().count();
        if self.cursor < count {
            self.cursor += 1;
        }
    }

    /// 光标向后跳一个单词（vim `w`）。
    pub fn move_word_forward(&mut self) {
        self.streak = None;
        let chars: Vec<char> = self.text.chars().collect();
        let mut index = self.cursor.min(chars.len());
        while index < chars.len() && !chars[index].is_whitespace() {
            index += 1;
        }
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        self.cursor = index;
    }

    /// 光标向前跳一个单词（vim `b`）。
    pub fn move_word_backward(&mut self) {
        self.streak = None;
        let chars: Vec<char> = self.text.chars().collect();
        let mut index = self.cursor.min(chars.len());
        while index > 0 && chars[index - 1].is_whitespace() {
            index -= 1;
        }
        while index > 0 && !chars[index - 1].is_whitespace() {
            index -= 1;
        }
        self.cursor = index;
    }

    /// 光标移到行首/全文开头。
    pub fn move_home(&mut self) {
        self.streak = None;
        self.cursor = 0;
    }

    /// 光标移到全文末尾。
    pub fn move_end(&mut self) {
        self.streak = None;
        self.cursor = self.text.chars().count();
    }

    /// 光标所在行首/行尾。
    pub fn move_line_start(&mut self) {
        self.streak = None;
        let chars: Vec<char> = self.text.chars().collect();
        let mut index = self.cursor.min(chars.len());
        while index > 0 && chars[index - 1] != '\n' {
            index -= 1;
        }
        self.cursor = index;
    }

    /// 光标移到当前行尾。
    pub fn move_line_end(&mut self) {
        self.streak = None;
        let chars: Vec<char> = self.text.chars().collect();
        let mut index = self.cursor.min(chars.len());
        while index < chars.len() && chars[index] != '\n' {
            index += 1;
        }
        self.cursor = index;
    }

    /// 取出当前文本并清空（用于提交）。
    pub fn take(&mut self) -> String {
        self.begin_edit(EditKind::Other);
        let value = std::mem::take(&mut self.text);
        let trimmed = value.trim().to_owned();
        if !trimmed.is_empty() {
            self.history.push(trimmed.clone());
        }
        self.cursor = 0;
        self.history_index = None;
        self.history_draft.clear();
        self.completion = None;
        self.attachments.clear();
        self.yank_span = None;
        trimmed
    }
}

/// 字符下标转字节下标（CJK 安全）。
pub(super) fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}
