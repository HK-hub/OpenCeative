//! 用户提问组件错误类型。

use crate::domain::error::StoreError;

/// 用户提问从校验、等待到持久化的统一错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuestionError {
    /// 配置关闭了用户提问工具。
    #[error("用户提问功能已禁用")]
    Disabled,
    /// 问题定义不合法。
    #[error("问题定义无效：{0}")]
    InvalidQuestions(String),
    /// 用户提交的答案不合法。
    #[error("用户回答无效：{0}")]
    InvalidAnswers(String),
    /// 等待用户回答超时。
    #[error("等待用户回答超时")]
    Expired,
    /// 等待用户回答的运行已取消。
    #[error("等待用户回答已取消")]
    Cancelled,
    /// 等待通道已关闭（接收方被移除）。
    #[error("问题等待通道已关闭")]
    Closed,
    /// 问题事件持久化失败。
    #[error("问题事件持久化失败：{0}")]
    Store(String),
}

impl From<StoreError> for QuestionError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.to_string())
    }
}

impl From<serde_json::Error> for QuestionError {
    fn from(error: serde_json::Error) -> Self {
        Self::Store(format!("问题数据序列化失败：{error}"))
    }
}
