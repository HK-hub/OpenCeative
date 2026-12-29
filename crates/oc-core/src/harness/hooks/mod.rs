//! Hook 体系：用户提交、工具执行前后与 turn 结束的可插拔事件点
//! （对齐 Claude Code/Codex Hooks 语义）。
//!
//! 与策略/审批的分工：策略决定 allow/ask/deny，审批负责人工确认，
//! Hook 则提供**旁路观察与可编程阻断**（例如审计、注入检测、自定义前置校验），
//! 不改变策略规则本身。

mod ports;
mod registry;
mod types;

pub use ports::Hook;
pub use registry::{AuditHook, HookRegistry, RecordingHook};
pub use types::{HookContext, HookDecision, HookEvent, HookPayload, HookScope, StopOutcome};
