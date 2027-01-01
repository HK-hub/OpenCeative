//! Core 的 JSON-RPC 请求分发与连接级握手状态。
//!
//! 每个连接拥有独立的 `ConnectionState`；只有成功完成 `initialize` 后，
//! 该连接才能调用其他方法。所有数据访问均通过仓储接口完成，
//! 不直接触碰 SQL 或具体存储实现。

pub mod acp;
mod constants;
mod dispatch;
mod handlers;
mod response;
mod service;
mod service_mcp;
mod state;

pub use service::CoreService;
pub use state::{ConnectionState, CoreInitError};
