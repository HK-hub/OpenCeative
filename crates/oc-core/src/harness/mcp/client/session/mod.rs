//! MCP 会话实现子模块：连接生命周期、工具调用与资源/提示词目录适配。

mod catalog;
mod service;

pub use service::RmcpSession;
