//! 模态浮层状态类型（由 `state` 重导出）。

use oc_protocol::{ApprovalRequest, PendingQuestion, SessionController};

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
}
