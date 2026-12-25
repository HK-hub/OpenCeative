//! MCP 客户端侧数据类型：协议代际、连接信息、工具描述与调用结果。

use serde_json::Value;

use crate::harness::mcp::McpHandshakeMode;

/// MCP 协议代际。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpProtocolEra {
    /// Legacy 握手协议（≤ 2025-11-25）。
    Legacy,
    /// 无状态 2026-07-28 协议。
    Stateless2026,
}

/// 协商完成后的连接信息。
#[derive(Debug, Clone, PartialEq)]
pub struct McpConnectionInfo {
    /// 协议代际。
    pub era: McpProtocolEra,
    /// 协商后的协议版本字符串。
    pub protocol_version: String,
    /// 服务器能力声明。
    pub server_capabilities: Value,
    /// 服务器信息（`name`/`version` 等）。
    pub server_info: Value,
    /// 服务器指令文本。
    pub instructions: Option<String>,
}

/// MCP 提供的工具描述。
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolDescriptor {
    /// 服务器内工具原名。
    pub name: String,
    /// 工具描述。
    pub description: String,
    /// 参数 JSON Schema。
    pub input_schema: Value,
}

/// 一次 MCP 工具调用结果。
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolCallResult {
    /// 合并后的文本内容或结构化内容 JSON。
    pub content: String,
    /// 服务器是否标记调用失败。
    pub is_error: bool,
    /// 原始响应，便于诊断与审计。
    pub raw: Value,
}

/// 会话连接参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSessionOptions {
    /// 协议模式。
    pub handshake: McpHandshakeMode,
    /// 客户端名称。
    pub client_name: String,
    /// 客户端版本。
    pub client_version: String,
    /// 握手与请求超时（毫秒）。
    pub timeout_ms: u64,
}
