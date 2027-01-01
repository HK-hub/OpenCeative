//! 模态浮层状态类型（由 `state` 重导出）。

use oc_protocol::{ApprovalRequest, CheckpointPreview, PendingQuestion, SessionController};

use crate::i18n::Text;

/// 提问表单焦点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionFocus {
    /// 选项列表。
    Options,
    /// 自定义答案输入。
    Custom,
    /// 最终补充输入。
    Supplement,
}

/// 提问表单状态。
#[derive(Debug, Clone)]
pub struct QuestionForm {
    /// 问题组。
    pub question: PendingQuestion,
    /// 当前问题下标。
    pub current: usize,
    /// 每题已选选项下标。
    pub selections: Vec<Vec<usize>>,
    /// 每题自定义答案。
    pub custom: Vec<String>,
    /// 最终补充说明。
    pub supplement: String,
    /// 当前焦点。
    pub focus: QuestionFocus,
    /// 选项光标。
    pub option_cursor: usize,
}

impl QuestionForm {
    /// 由待回答问题组创建表单。
    pub fn new(question: PendingQuestion) -> Self {
        let count = question.questions.len();
        Self {
            question,
            current: 0,
            selections: vec![Vec::new(); count],
            custom: vec![String::new(); count],
            supplement: String::new(),
            focus: QuestionFocus::Options,
            option_cursor: 0,
        }
    }
}

/// 列表面板类别（Todo / Task / Goal / Cron / Background / Subagents）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// 会话待办。
    Todo,
    /// 任务板。
    Tasks,
    /// 会话目标。
    Goal,
    /// Cron 定时任务。
    Cron,
    /// 后台任务。
    Background,
    /// 子代理会话。
    Subagents,
}

/// 设置页标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    /// 本地 TUI 偏好。
    Local,
    /// Core 配置中心。
    Core,
    /// 键位覆盖。
    Keymap,
}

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
}

/// 单行输入浮层状态。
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

fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

/// 单条转录搜索命中。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    /// 命中的转录条目下标。
    pub item_index: usize,
    /// 预览片段（命中条目摘要）。
    pub preview: String,
}

/// 模态浮层。
#[derive(Debug, Clone)]
pub enum Overlay {
    /// 帮助。
    Help,
    /// 命令面板。
    CommandPalette {
        /// 过滤查询。
        query: String,
        /// 选中下标。
        selected: usize,
    },
    /// 会话切换。
    SessionPicker {
        /// 选中下标。
        selected: usize,
    },
    /// 模型选择。
    ModelPicker {
        /// 选中下标。
        selected: usize,
    },
    /// 模式选择。
    ModePicker {
        /// 选中下标。
        selected: usize,
    },
    /// Agent 选择。
    AgentPicker {
        /// 选中下标。
        selected: usize,
    },
    /// 审批弹窗。
    Approval {
        /// 待审批请求。
        approval: ApprovalRequest,
        /// 规则解释（可选）。
        explain: Option<String>,
        /// 选中动作（0 允许一次，1 本会话允许，2 拒绝）。
        selected: usize,
    },
    /// 提问表单。
    Question(QuestionForm),
    /// 控制权冲突。
    Conflict {
        /// 当前持有者。
        controller: SessionController,
        /// 选中动作（0 接管，1 只读，2 取消）。
        selected: usize,
    },
    /// 转录 pager（只读全文）。
    Transcript {
        /// 顶部行偏移。
        scroll: usize,
    },
    /// Inbox 队列面板。
    Inbox {
        /// 选中下标。
        selected: usize,
    },
    /// 检查点选择器（`/rewind`）。
    Checkpoints {
        /// 选中下标。
        selected: usize,
    },
    /// 检查点恢复预览。
    CheckpointPreview {
        /// 预览结果。
        preview: Box<CheckpointPreview>,
        /// 选中动作（0 全部恢复，1 仅对话，2 取消）。
        selected: usize,
    },
    /// 转录搜索结果。
    Search {
        /// 查询串。
        query: String,
        /// 命中列表。
        matches: Vec<SearchMatch>,
        /// 选中下标。
        selected: usize,
    },
    /// 会话面板（Todo / Task / Goal / Cron / Background / Subagents）。
    Panel {
        /// 面板类别。
        kind: PanelKind,
        /// 选中下标。
        selected: usize,
    },
    /// 主题选择器。
    ThemePicker {
        /// 选中下标。
        selected: usize,
    },
    /// 权限规则页。
    Rules {
        /// 选中下标。
        selected: usize,
    },
    /// 设置页。
    Settings {
        /// 当前标签。
        tab: SettingsTab,
        /// 选中下标。
        selected: usize,
    },
    /// 终端面板。
    Terminal,
    /// 文本输出查看器（后台任务输出）。
    TextOutput {
        /// 标题。
        title: Text,
        /// 行内容。
        lines: Vec<String>,
        /// 滚动偏移。
        scroll: usize,
    },
    /// 单行输入浮层。
    Prompt(PromptState),
}
