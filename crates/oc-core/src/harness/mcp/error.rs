//! MCP 统一错误类型与 JSON-RPC 错误码映射。

use super::constants::{
    RPC_HEADER_MISMATCH, RPC_MISSING_CLIENT_CAPABILITY, RPC_UNSUPPORTED_PROTOCOL_VERSION,
    SUPPORTED_VERSIONS_DATA_FIELD,
};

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
    /// 服务器未声明或不支持所请求的能力。
    #[error("MCP 服务器不支持该能力：{0}")]
    Unsupported(String),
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
