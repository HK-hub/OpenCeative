//! MCP 客户端端口：会话、会话工厂与客户端管理器。

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{McpError, McpFuture, McpServerConfig};

use super::types::{
    McpCatalogChangeSink, McpConnectionInfo, McpPromptDescriptor, McpPromptResult,
    McpResourceDescriptor, McpResourceReadResult, McpResourceTemplateDescriptor, McpToolCallResult,
    McpToolDescriptor,
};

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
    /// 列出服务器提供的静态资源。
    fn list_resources(
        &self,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceDescriptor>, McpError>>;
    /// 列出资源 URI 模板。
    fn list_resource_templates(
        &self,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceTemplateDescriptor>, McpError>>;
    /// 按 URI 读取资源内容。
    fn read_resource(
        &self,
        uri: String,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpResourceReadResult, McpError>>;
    /// 列出服务器提供的提示词模板。
    fn list_prompts(
        &self,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpPromptDescriptor>, McpError>>;
    /// 获取提示词渲染后的消息。
    fn get_prompt(
        &self,
        name: String,
        arguments: BTreeMap<String, String>,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpPromptResult, McpError>>;
    /// 关闭会话并释放子进程/HTTP 连接。
    fn close(&self) -> McpFuture<'_, Result<(), McpError>>;
}

/// 会话工厂端口：按服务器配置建立 [`McpSession`]。
pub trait McpSessionFactory: Send + Sync {
    /// 建立到指定服务器的会话。
    fn connect(
        &self,
        config: &McpServerConfig,
        changes: Arc<dyn McpCatalogChangeSink>,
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
    /// 返回已配置启用的服务器名称（排序）。
    fn server_names(&self) -> Vec<String>;
    /// 列出服务器资源（带缓存与失效）。
    fn list_resources(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceDescriptor>, McpError>>;
    /// 列出服务器资源模板（带缓存与失效）。
    fn list_resource_templates(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceTemplateDescriptor>, McpError>>;
    /// 读取服务器资源。
    fn read_resource(
        &self,
        server: &str,
        uri: String,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpResourceReadResult, McpError>>;
    /// 列出服务器提示词（带缓存与失效）。
    fn list_prompts(
        &self,
        server: &str,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpPromptDescriptor>, McpError>>;
    /// 获取服务器提示词。
    fn get_prompt(
        &self,
        server: &str,
        name: String,
        arguments: BTreeMap<String, String>,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpPromptResult, McpError>>;
    /// 返回指定服务器的工具目录 revision（通知或重连时递增）。
    fn tool_list_revision(&self, server: &str) -> u64;
    /// 返回全局目录变化 revision（任一服务器工具目录变化时递增）。
    fn catalog_change_revision(&self) -> u64;
    /// 等待全局目录变化 revision 大于 `since`。
    fn wait_catalog_change(&self, since: u64) -> McpFuture<'_, Result<u64, McpError>>;
}
