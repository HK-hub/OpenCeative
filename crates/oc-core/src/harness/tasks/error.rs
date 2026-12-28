//! 任务领域错误。

use super::types::TaskStatus;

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
    /// 依赖未完成导致无法推进。
    #[error("任务 {id} 仍被阻塞，未完成依赖：{missing:?}")]
    Blocked {
        /// 目标任务。
        id: String,
        /// 未完成的依赖。
        missing: Vec<String>,
    },
    /// 非法状态流转。
    #[error("不能从 {from:?} 流转到 {to:?}")]
    InvalidTransition {
        /// 当前状态。
        from: TaskStatus,
        /// 目标状态。
        to: TaskStatus,
    },
    /// 任务不存在。
    #[error("任务不存在：{0}")]
    NotFound(String),
}
