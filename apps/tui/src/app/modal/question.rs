//! 提问表单状态：题目游标、每题选择、自定义答案与最终补充。

use oc_protocol::PendingQuestion;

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
///
/// 不变量：`selections`、`custom` 的长度始终等于 `question.questions.len()`，
/// `current` 始终落在有效题目范围内；`option_cursor` 不超过当前题选项数。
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
