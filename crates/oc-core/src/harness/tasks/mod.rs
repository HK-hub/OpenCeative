//! 任务系统（s12/s17）：会话级共享任务板，支持依赖、owner 认领与 revision CAS。
//!
//! 与 `todo_write` 的区别：任务**持久化**、带 `blocked_by` 依赖、可跨 turn 查询，
//! 并被队友 worker 空闲自动认领；认领结果与状态流转都在仓储事务内原子完成。

mod error;
mod rules;
mod types;

pub use error::TaskError;
pub use rules::{
    ClaimRejection, TransitionRejection, busy_task, check_claim, is_claimable,
    missing_dependencies, plan_transition,
};
pub use types::{
    INITIAL_TASK_REVISION, TaskBindOutcome, TaskBindWorktreeRequest, TaskClaimOutcome,
    TaskClaimRequest, TaskDraft, TaskItem, TaskOwner, TaskStatus, TaskStatusOutcome,
    TaskTransition, TaskUpdateRequest, ensure_dependencies_exist, validate_draft,
};
