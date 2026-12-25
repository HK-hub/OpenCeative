//! MCP 协议常量、工具命名常量与默认限制。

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
/// 服务器名与工具名清洗时允许保留的额外字符。
pub(crate) const SERVER_NAME_ALLOWED_EXTRA: [char; 2] = ['_', '-'];
/// JSON-RPC 错误码：请求头与请求体不一致（SEP-2243）。
pub(crate) const RPC_HEADER_MISMATCH: i64 = -32_020;
/// JSON-RPC 错误码：服务器要求但客户端未声明的能力。
pub(crate) const RPC_MISSING_CLIENT_CAPABILITY: i64 = -32_021;
/// JSON-RPC 错误码：服务器不支持请求的协议版本。
pub(crate) const RPC_UNSUPPORTED_PROTOCOL_VERSION: i64 = -32_022;
/// 协议版本不受支持错误中携带服务器支持列表的 `data` 字段名。
pub(crate) const SUPPORTED_VERSIONS_DATA_FIELD: &str = "supported";
