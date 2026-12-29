//! 默认 MCP 客户端管理器子模块：目录状态/缓存、会话生命周期与 `McpClientManager` 实现。

mod api;
mod service;
mod state;

pub use service::DefaultMcpClientManager;
