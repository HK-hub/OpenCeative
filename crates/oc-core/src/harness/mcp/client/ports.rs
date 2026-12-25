//! MCP 客户端端口：会话、会话工厂与客户端管理器。

use std::sync::Arc;

use serde_json::Value;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{McpError, McpFuture, McpServerConfig};

use super::types::{McpConnectionInfo, McpToolCallResult, McpToolDescriptor};

/// 已建立的 MCP 会话端口（隐藏 rmcp 具体类型，便于测试替换）。
pub trait McpSession: Send + Sync {
    /// 返回协商后的连接信息。
    fn info(&self) -> McpConnectionInfo;
    /// 发现全部工具（SDK 内自动处理分页与上限）。
    fn list_tools(&self) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
    /// 调用工具；支持取消、超时与 MRTR 多轮输入。
    fn call_tool(
        &self,
        tool_name: String,
        arguments: Value,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>>;
    /// 关闭会话并释放子进程/HTTP 连接。
    fn close(&self) -> McpFuture<'_, Result<(), McpError>>;
}

/// 会话工厂端口：按服务器配置建立 [`McpSession`]。
pub trait McpSessionFactory: Send + Sync {
    /// 建立到指定服务器的会话。
    fn connect(
        &self,
        config: &McpServerConfig,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>>;
}

/// MCP 客户端管理端口。
pub trait McpClientManager: Send + Sync {
    /// 确保指定服务器已建立连接与协议协商。
    fn ensure_connected(&self, server: &str) -> McpFuture<'_, Result<(), McpError>>;
    /// 列出服务器工具（带缓存）。
    fn list_tools(&self, server: &str) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
    /// 调用服务器工具。
    fn call_tool(
        &self,
        server: &str,
        tool_name: &str,
        arguments: Value,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>>;
    /// 清空工具缓存并重新发现。
    fn refresh_tools(
        &self,
        server: &str,
    ) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
}
