//! `/btw` 侧问浮层状态。

/// 侧问回答浮层。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideQuestionView {
    /// 用户问题。
    pub question: String,
    /// 回答；仍在等待时为 `None`。
    pub answer: Option<String>,
    /// 失败信息；成功时为 `None`。
    pub error: Option<String>,
    /// 顶部滚动偏移。
    pub scroll: usize,
}

impl SideQuestionView {
    /// 创建等待回答的侧问浮层。
    pub fn new(question: impl Into<String>) -> Self {
        Self {
            question: question.into(),
            answer: None,
            error: None,
            scroll: 0,
        }
    }
}
