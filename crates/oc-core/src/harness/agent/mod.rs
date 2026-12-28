//! Agent 体系：定义（数据）+ Agent 端口 + ReAct 实现 + 注册表 + 工具白名单视图。
//!
//! 循环本身仍由 `oc-agent::AgentRun` 纯状态机与 `StateMachineAgentLoop` 驱动；
//! 本模块只负责把「Agent 定义」装配成可运行的 `AgentLoop`，不复制循环逻辑。

mod builder;
mod core;
mod ports;
mod react;
mod registry;
mod scoped_tools;
mod types;

pub use builder::ReActAgentBuilder;
pub use core::ReActCore;
pub use ports::{Agent, AgentBuildContext};
pub use react::{ReActAgent, validate_definition};
pub use registry::AgentRegistry;
pub use scoped_tools::ScopedToolRegistry;
pub use types::{AgentDefinition, AgentKind};
