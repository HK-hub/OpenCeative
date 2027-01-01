//! MCP（Model Context Protocol）客户端与工具适配器。
//!
//! 协议与传输实现复用官方 Rust SDK [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk)，
//! 本项目只负责：配置解析与作用域、协议模式映射（Legacy / 2026-07-28 / Auto）、
//! 会话缓存与重连、统一错误分类、工具适配与注册到 `ToolRegistry`。
//!
//! 两代协议同时支持：
//! - **Legacy（≤ 2025-11-25）**：`initialize` + `notifications/initialized` 握手，
//!   Streamable HTTP 使用 `Mcp-Session-Id`；
//! - **Stateless（2026-07-28）**：无握手/无会话，`server/discover` 发现能力，每个请求
//!   通过 `_meta` 声明版本与客户端身份，HTTP 携带 `Mcp-Method` / `Mcp-Name` 等标准头。
//! - **Auto（默认）**：由 `rmcp` 自动探测 `server/discover` 并在旧服务器上回退
//!   `initialize`（`legacy_version = 2025-11-25`）。

mod client;
mod config;
mod constants;
mod elicitation;
mod error;
mod naming;
pub(crate) mod oauth_device;
pub(crate) mod oauth_store;
mod server_requests;
mod settings;
mod tool;

pub use client::{
    DefaultMcpClientManager, McpCatalogChangeSink, McpCatalogKind, McpClientManager,
    McpConnectionInfo, McpPromptArgument, McpPromptDescriptor, McpPromptMessage, McpPromptResult,
    McpProtocolEra, McpResourceContent, McpResourceDescriptor, McpResourceReadResult,
    McpResourceTemplateDescriptor, McpServerCapabilities, McpSession, McpSessionFactory,
    McpSessionOptions, McpToolCallResult, McpToolDescriptor, McpToolSyncHandle, McpToolSyncService,
    RmcpSession, RmcpSessionFactory, register_mcp_tools,
};
pub use config::{
    McpClientCapabilities, McpHandshakeMode, McpOAuthConfig, McpOAuthFlow, McpServerConfig,
    McpTransportConfig,
};
pub use constants::{
    DEFAULT_CREDENTIAL_HEADER, DEFAULT_CREDENTIAL_PREFIX, DEFAULT_MCP_MAX_LIST_PAGES,
    DEFAULT_MCP_OAUTH_CALLBACK_TIMEOUT_MS, DEFAULT_MCP_REQUEST_TIMEOUT_MS,
    DEFAULT_MCP_RESOURCE_MAX_BYTES, LEGACY_PROTOCOL_VERSION, MAX_MCP_DEVICE_POLL_INTERVAL_MS,
    MAX_MCP_LIST_PAGES, MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS, MAX_MCP_RESOURCE_MAX_BYTES,
    MCP_MAX_MESSAGE_BYTES, MCP_TOOL_NAME_SEPARATOR, MCP_TOOL_PREFIX,
    MIN_MCP_DEVICE_POLL_INTERVAL_MS, MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS, MIN_MCP_RESOURCE_MAX_BYTES,
    STATELESS_PROTOCOL_VERSION,
};
pub use elicitation::{McpElicitationBroker, PendingElicitation};
pub use error::McpError;
pub use naming::mcp_tool_name;
pub use server_requests::{
    DenyMcpServerRequestHandler, McpElicitationAction, McpElicitationRequest,
    McpElicitationResponse, McpSamplingMessage, McpSamplingRequest, McpSamplingResponse,
    McpServerRequestFuture, McpServerRequestHandler, ProviderMcpServerRequestHandler,
};
pub use settings::McpSettings;
pub use tool::McpToolAdapter;

/// MCP 异步操作返回类型。
pub type McpFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;
