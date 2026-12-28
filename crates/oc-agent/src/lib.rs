//! 无 IO、可序列化、可恢复的 `AgentRun` 纯状态机。
//!
//! 本 crate 只负责 Agent 的决策：模型步数预算、模型响应与工具 ticket 校验、
//! 工具结果收敛和终止状态。所有网络、文件、数据库与进程调用都必须由
//! `oc-core` 中的 driver 完成。

#![forbid(unsafe_code)]

mod error;
mod settings;
mod state_machine;
mod strategy;
mod types;

pub use error::AgentRunError;
pub use settings::{
    AgentRunConfig, AgentSettings, AgentSettingsError, DEFAULT_MAX_COST_MICROS,
    DEFAULT_MAX_MODEL_CALLS, DEFAULT_MAX_OUTPUT_TOKENS, DEFAULT_MAX_TOOL_CALLS,
    DEFAULT_MAX_TOTAL_TOKENS, DEFAULT_MAX_WALL_TIME_MS,
};
pub use state_machine::AgentRun;
pub use strategy::LoopStrategy;
pub use types::{RunPhase, ToolResult};
