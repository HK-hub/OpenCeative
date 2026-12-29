//! OpenCreative 确定性测试支撑：端口级故障注入、脚本化替身与断言辅助。
//!
//! 本 crate 只用于测试目标（dev-dependency），不进入生产二进制。所有故障
//! 注入器只实现 `oc-core` 既有端口，不绕过组合根，不依赖真实网络、真实
//! 模型或本机工具；[`FaultInjector`] 按调用序号确定性命中并记录注入次数。
//!
//! 模块：
//! - `injector`：`Trigger` 与 [`FaultInjector`] 触发门控；
//! - `provider`：[`FaultInjectingProvider`] 与 [`ProviderFault`]（限流/5xx/超时/流中断/挂起）；
//! - `transport`：[`FaultInjectingTransport`] 与 [`TransportFault`]（HTTP 状态/损坏 SSE/截断流）；
//! - `repository`：[`FaultInjectingUnitOfWorkFactory`]（提交失败回滚）；
//! - `tool`：[`FaultInjectingTool`] 与 [`ScriptedTool`]；
//! - `workspace`：[`TestDir`]；[`assertions`]：事件断言辅助。

#![forbid(unsafe_code)]

pub mod assertions;
mod injector;
mod provider;
mod repository;
mod tool;
mod transport;
mod workspace;

pub use assertions::{assert_contiguous_event_seq, count_events, last_event};
pub use injector::{FaultInjector, Trigger};
pub use provider::{FaultInjectingProvider, ProviderFault};
pub use repository::{FaultInjectingUnitOfWorkFactory, with_injected_unit_of_work_fault};
pub use tool::{FaultInjectingTool, ScriptedTool, ToolFault};
pub use transport::{FaultInjectingTransport, TransportFault};
pub use workspace::TestDir;
