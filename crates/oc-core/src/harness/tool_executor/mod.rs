//! 工具执行管线：Schema 校验 → 策略/护栏 → 审批 → 执行环境 → 结果治理。
//!
//! 内置工具、插件工具与未来 MCP 工具都必须经过 [`DefaultToolExecutor`]，
//! 由它统一发出事件、记录遥测、绑定审批并落实执行环境 fail-closed。

mod approve;
mod assembly;
mod constants;
mod deps;
mod digest;
mod events;
mod execute;
mod executor;
mod hook_events;
mod ports;
mod prepare;
mod result_policy;
mod scheduling;
mod types;

pub use assembly::{ToolExecutorAssembly, assemble_tool_executor};
pub use deps::ToolExecutorDeps;
pub(crate) use digest::arguments_digest;
pub use executor::DefaultToolExecutor;
pub use ports::{ToolExecutor, ToolResultPolicy};
pub use result_policy::DefaultToolResultPolicy;
pub use scheduling::{DefaultToolSchedulingPolicy, ToolSchedulingPolicy, plan_batches};
pub use types::{
    ToolBinding, ToolEventPolicy, ToolExecutionFuture, ToolExecutionRecord, ToolExecutionRequest,
};
