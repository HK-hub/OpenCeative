//! 任务系统（s12）：会话级共享任务板，支持依赖与状态流转。
//!
//! 与 `todo_write` 的区别：任务**持久化**、带 `blocked_by` 依赖、可跨 turn 查询，
//! 是后续 Subagent/Teams 共享任务板的底座（owner/claim/revision 留待 Teams 批次）。

mod error;
mod types;

pub use error::TaskError;
pub use types::{
    TaskDraft, TaskItem, TaskStatus, ensure_dependencies_exist, ensure_transition, validate_draft,
};
