//! 任务领域错误。

/// 任务校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TaskError {
    /// 标题为空。
    #[error("任务标题不能为空")]
    EmptySubject,
    /// 依赖不存在。
    #[error("依赖的任务不存在：{0}")]
    UnknownDependency(String),
    /// 依赖重复。
    #[error("依赖的任务重复：{0}")]
    DuplicateDependency(String),
}
