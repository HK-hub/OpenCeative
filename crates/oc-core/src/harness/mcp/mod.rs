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
mod tool;

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

pub use client::{
    DefaultMcpClientManager, McpClientManager, McpConnectionInfo, McpProtocolEra, McpSession,
    McpSessionFactory, McpSessionOptions, McpToolCallResult, McpToolDescriptor, RmcpSession,
    RmcpSessionFactory, register_mcp_tools,
};
pub use tool::McpToolAdapter;

/// MCP 工具名前缀：`mcp__<server>__<tool>`。
pub const MCP_TOOL_PREFIX: &str = "mcp__";
/// 工具名分隔符。
pub const MCP_TOOL_NAME_SEPARATOR: &str = "__";
/// Legacy 最新协议版本。
pub const LEGACY_PROTOCOL_VERSION: &str = "2025-11-25";
/// 无状态新版协议版本（MCP 2026-07-28）。
pub const STATELESS_PROTOCOL_VERSION: &str = "2026-07-28";
/// 默认 MCP 请求超时（毫秒）。
pub const DEFAULT_MCP_REQUEST_TIMEOUT_MS: u64 = 30_000;
/// 工具发现最大页数。
pub const MAX_MCP_TOOL_PAGES: usize = 50;
/// 单条 MCP 消息最大字节数（由 rmcp 传输层执行）。
pub const MCP_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
/// 默认凭据注入头名称。
pub const DEFAULT_CREDENTIAL_HEADER: &str = "Authorization";
/// 默认凭据前缀。
pub const DEFAULT_CREDENTIAL_PREFIX: &str = "Bearer ";
/// JSON-RPC 错误码：请求头与请求体不一致（SEP-2243）。
const RPC_HEADER_MISMATCH: i64 = -32_020;
/// JSON-RPC 错误码：服务器要求但客户端未声明的能力。
const RPC_MISSING_CLIENT_CAPABILITY: i64 = -32_021;
/// JSON-RPC 错误码：服务器不支持请求的协议版本。
const RPC_UNSUPPORTED_PROTOCOL_VERSION: i64 = -32_022;
/// 协议版本不受支持错误中携带服务器支持列表的 `data` 字段名。
const SUPPORTED_VERSIONS_DATA_FIELD: &str = "supported";
const SERVER_NAME_ALLOWED_EXTRA: [char; 2] = ['_', '-'];

/// MCP 异步操作返回类型。
pub type McpFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

fn default_enabled() -> bool {
    true
}

fn default_request_timeout_ms() -> u64 {
    DEFAULT_MCP_REQUEST_TIMEOUT_MS
}

/// MCP 握手/协议选择模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum McpHandshakeMode {
    /// 自动：优先 `server/discover`（2026-07-28），旧服务器回退 `initialize`（2025-11-25）。
    #[default]
    Auto,
    /// 仅使用无状态 2026-07-28 协议（`server/discover`）。
    #[serde(alias = "discover")]
    Modern,
    /// 仅使用 Legacy 协议（`initialize` 握手）。
    #[serde(alias = "initialize")]
    Legacy,
}

/// MCP 传输配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpTransportConfig {
    /// 通过本地子进程 stdio 通信（换行分隔 JSON-RPC）。
    Stdio {
        /// 可执行文件。
        command: String,
        /// 参数列表。
        #[serde(default)]
        args: Vec<String>,
        /// 附加环境变量（敏感值应由进程环境或凭据提供者管理）。
        #[serde(default)]
        env: BTreeMap<String, String>,
        /// 可选工作目录。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
    /// 通过 Streamable HTTP 通信（同时支持 Legacy 会话与 2026-07-28 无状态）。
    StreamableHttp {
        /// 服务器端点 URL（仅 http/https）。
        url: String,
        /// 附加静态请求头。
        #[serde(default)]
        headers: BTreeMap<String, String>,
        /// 可选凭据引用（如 `credential:env/MCP_TOKEN`），禁止明文。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_ref: Option<String>,
        /// 凭据注入的请求头名称（默认 `Authorization`）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_header: Option<String>,
        /// 凭据前缀（默认 `Bearer `）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_prefix: Option<String>,
    },
}

/// 单个 MCP 服务器配置（存储在 `mcp.servers` 配置项中）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    /// 服务器名称，用于工具命名空间与日志。
    pub name: String,
    /// 是否启用。
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// 传输配置。
    #[serde(flatten)]
    pub transport: McpTransportConfig,
    /// 协议模式。
    #[serde(default)]
    pub handshake: McpHandshakeMode,
    /// 单次请求与握手超时毫秒数。
    #[serde(default = "default_request_timeout_ms")]
    pub request_timeout_ms: u64,
}

impl McpServerConfig {
    /// 校验配置合法性。
    pub fn validate(&self) -> Result<(), McpError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(McpError::InvalidConfig("MCP 服务器名称不能为空".to_owned()));
        }
        if !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || SERVER_NAME_ALLOWED_EXTRA.contains(&character)
        }) {
            return Err(McpError::InvalidConfig(format!(
                "MCP 服务器名称仅允许字母、数字、下划线与连字符：{name}"
            )));
        }
        if self.request_timeout_ms == 0 {
            return Err(McpError::InvalidConfig(
                "MCP request_timeout_ms 必须大于 0".to_owned(),
            ));
        }
        match &self.transport {
            McpTransportConfig::Stdio { command, .. } => {
                if command.trim().is_empty() {
                    return Err(McpError::InvalidConfig(
                        "MCP stdio command 不能为空".to_owned(),
                    ));
                }
            }
            McpTransportConfig::StreamableHttp {
                url,
                headers,
                credential_ref,
                credential_header,
                credential_prefix,
            } => {
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(McpError::InvalidConfig(format!(
                        "MCP Streamable HTTP URL 仅支持 http/https：{url}"
                    )));
                }
                for (header, value) in headers {
                    if header.trim().is_empty() || value.contains(['\r', '\n']) {
                        return Err(McpError::InvalidConfig(format!(
                            "MCP HTTP 请求头非法：{header}"
                        )));
                    }
                }
                if credential_ref
                    .as_deref()
                    .is_some_and(|reference| reference.trim().is_empty())
                {
                    return Err(McpError::InvalidConfig(
                        "MCP credential_ref 不能为空字符串".to_owned(),
                    ));
                }
                if credential_header
                    .as_deref()
                    .is_some_and(|header| header.trim().is_empty())
                {
                    return Err(McpError::InvalidConfig(
                        "MCP credential_header 不能为空".to_owned(),
                    ));
                }
                if credential_prefix
                    .as_deref()
                    .is_some_and(|prefix| prefix.contains(['\r', '\n']))
                {
                    return Err(McpError::InvalidConfig(
                        "MCP credential_prefix 不能包含换行".to_owned(),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// MCP 错误分类。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum McpError {
    /// 配置非法。
    #[error("MCP 配置无效：{0}")]
    InvalidConfig(String),
    /// 传输/进程错误或连接关闭。
    #[error("MCP 传输错误：{0}")]
    Transport(String),
    /// 协议响应不符合预期。
    #[error("MCP 协议错误：{0}")]
    Protocol(String),
    /// 服务器返回 JSON-RPC 错误。
    #[error("MCP 服务端错误（{code}）：{message}")]
    Rpc {
        /// JSON-RPC 错误码。
        code: i64,
        /// 错误消息。
        message: String,
    },
    /// 认证失败（HTTP 401/403 或凭据解析失败）。
    #[error("MCP 认证失败：{0}")]
    Auth(String),
    /// 非 JSON-RPC 的 HTTP 错误。
    #[error("MCP HTTP 错误（{status}）：{message}")]
    HttpStatus {
        /// HTTP 状态码。
        status: u16,
        /// 截断后的响应体诊断信息。
        message: String,
    },
    /// 请求头与请求体不一致（-32020）。
    #[error("MCP 请求头与请求体不一致：{0}")]
    HeaderMismatch(String),
    /// 缺少服务器要求的客户端能力（-32021）。
    #[error("MCP 缺少服务器要求的客户端能力：{0}")]
    MissingClientCapability(String),
    /// 协议版本不受服务器支持（-32022）。
    #[error("MCP 协议版本不受支持，服务器支持：{supported:?}")]
    UnsupportedProtocolVersion {
        /// 服务器声明的支持版本列表。
        supported: Vec<String>,
    },
    /// 请求被取消。
    #[error("MCP 请求已取消")]
    Cancelled,
    /// 请求超时。
    #[error("MCP 请求超时（{0}ms）")]
    Timeout(u64),
    /// 服务器未配置或未连接。
    #[error("MCP 服务器不存在或未连接：{0}")]
    NotConnected(String),
    /// 工具名称冲突。
    #[error("MCP 工具名称冲突：{0}")]
    ToolConflict(String),
}

impl McpError {
    pub(crate) fn from_rpc(code: i64, message: String, data: Option<&serde_json::Value>) -> Self {
        match code {
            RPC_HEADER_MISMATCH => Self::HeaderMismatch(message),
            RPC_MISSING_CLIENT_CAPABILITY => Self::MissingClientCapability(message),
            RPC_UNSUPPORTED_PROTOCOL_VERSION => {
                let supported = data
                    .and_then(|data| data.get(SUPPORTED_VERSIONS_DATA_FIELD))
                    .and_then(serde_json::Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                Self::UnsupportedProtocolVersion { supported }
            }
            _ => Self::Rpc { code, message },
        }
    }
}

/// 生成 MCP 工具的全局名称 `mcp__<server>__<tool>`，并清洗非法字符。
pub fn mcp_tool_name(server: &str, tool: &str) -> String {
    format!(
        "{MCP_TOOL_PREFIX}{}{MCP_TOOL_NAME_SEPARATOR}{}",
        sanitize_tool_segment(server),
        sanitize_tool_segment(tool)
    )
}

fn sanitize_tool_segment(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || SERVER_NAME_ALLOWED_EXTRA.contains(&character) {
                character
            } else {
                '_'
            }
        })
        .collect()
}
