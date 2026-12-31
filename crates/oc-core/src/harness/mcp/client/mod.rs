//! 基于官方 `rmcp` SDK 的 MCP 客户端适配层。
//!
//! 协议握手、2026-07-28 无状态元数据/标准 HTTP 头/会话恢复、SSE 解析、MRTR 多轮
//! 输入等均由 `rmcp` 提供；本模块只负责配置映射、会话缓存与重连、错误分类与
//! 工具适配。

mod catalog_mapping;
mod factory;
mod handler;
mod manager;
mod mapping;
mod oauth;
mod ports;
mod registration;
mod session;
mod subscription;
mod sync;
mod types;

pub use factory::RmcpSessionFactory;
pub use manager::DefaultMcpClientManager;
pub use ports::{McpClientManager, McpSession, McpSessionFactory};
pub use registration::register_mcp_tools;
pub use session::RmcpSession;
pub use sync::{McpToolSyncHandle, McpToolSyncService};
pub use types::{
    McpCatalogChangeSink, McpCatalogKind, McpConnectionInfo, McpPromptArgument,
    McpPromptDescriptor, McpPromptMessage, McpPromptResult, McpProtocolEra, McpResourceContent,
    McpResourceDescriptor, McpResourceReadResult, McpResourceTemplateDescriptor,
    McpServerCapabilities, McpSessionOptions, McpToolCallResult, McpToolDescriptor,
};
