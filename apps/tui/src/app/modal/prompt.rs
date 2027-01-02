//! 单行输入浮层状态：用途、标题、文本与光标位置。

use crate::i18n::Text;

/// 单行输入浮层的用途。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptPurpose {
    /// 转录搜索。
    SearchTranscript,
    /// 设置会话目标。
    GoalObjective,
    /// 重命名当前会话。
    RenameSession,
    /// 修改 Core 配置值。
    EditConfigValue {
        /// 配置键。
        key: String,
    },
    /// 设置键位覆盖。
    EditKeyBinding {
        /// 动作名。
        action: String,
    },
    /// 新终端启动命令（可空表示默认 shell）。
    TerminalCommand,
    /// 导出转录到文件。
    ExportPath,
    /// 切换会话工作目录（`/cd <path>`）。
    ChangeCwd,
    /// 添加附加授权工作目录（`/add-dir <path>`）。
    AddDirectory,
    /// 用户 Shell 命令（`!` 模式）。
    ShellCommand,
    /// `/btw` 侧问问题。
    SideQuestion,
}

/// 单行输入浮层状态。
///
/// `cursor` 以字符（而非字节）为单位，所有编辑方法内部做字符到字节的换算，
/// 保证 CJK 与 Emoji 输入不会截断多字节序列。
#[derive(Debug, Clone)]
pub struct PromptState {
    /// 用途。
    pub purpose: PromptPurpose,
    /// 标题文案键。
    pub title: Text,
    /// 当前文本。
    pub value: String,
    /// 光标字符下标。
    pub cursor: usize,
}

impl PromptState {
    /// 创建带初始值的输入浮层。
    pub fn new(purpose: PromptPurpose, title: Text, value: impl Into<String>) -> Self {
        let value = value.into();
        let cursor = value.chars().count();
        Self {
            purpose,
            title,
            value,
            cursor,
        }
    }

    /// 光标处插入文本。
    pub fn insert_str(&mut self, text: &str) {
        let byte = char_to_byte(&self.value, self.cursor);
        self.value.insert_str(byte, text);
        self.cursor += text.chars().count();
    }

    /// 删除光标前一个字符。
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = char_to_byte(&self.value, self.cursor);
        let start = char_to_byte(&self.value, self.cursor - 1);
        self.value.replace_range(start..end, "");
        self.cursor -= 1;
    }

    /// 删除光标处字符。
    pub fn delete(&mut self) {
        let count = self.value.chars().count();
        if self.cursor >= count {
            return;
        }
        let start = char_to_byte(&self.value, self.cursor);
        let end = char_to_byte(&self.value, self.cursor + 1);
        self.value.replace_range(start..end, "");
    }
}

/// 把字符下标换算为字节下标；越界时返回文本长度。
fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}
