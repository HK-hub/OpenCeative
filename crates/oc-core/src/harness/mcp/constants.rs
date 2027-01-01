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
/// OAuth 交互式回调默认等待时长（毫秒）。
pub const DEFAULT_MCP_OAUTH_CALLBACK_TIMEOUT_MS: u64 = 300_000;
/// OAuth 交互式回调最短等待时长（毫秒）。
pub const MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS: u64 = 10_000;
/// OAuth 交互式回调最长等待时长（毫秒）。
pub const MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS: u64 = 900_000;
/// 设备码轮询间隔下界（毫秒）。
pub const MIN_MCP_DEVICE_POLL_INTERVAL_MS: u64 = 100;
/// 设备码轮询间隔上界（毫秒）。
pub const MAX_MCP_DEVICE_POLL_INTERVAL_MS: u64 = 60_000;
/// 工具/资源/模板/提示词列表默认分页上限。
pub const DEFAULT_MCP_MAX_LIST_PAGES: usize = 50;
/// 列表分页上限的最大允许值。
pub const MAX_MCP_LIST_PAGES: usize = 500;
/// 单个文本资源默认读取上限（字节）。
pub const DEFAULT_MCP_RESOURCE_MAX_BYTES: usize = 1_048_576;
/// 资源读取上限最小值（字节）。
pub const MIN_MCP_RESOURCE_MAX_BYTES: usize = 1_024;
/// 资源读取上限最大值（字节）。
pub const MAX_MCP_RESOURCE_MAX_BYTES: usize = 16 * 1024 * 1024;
/// 默认 Elicitation 等待超时（毫秒，5 分钟）。
pub const DEFAULT_MCP_ELICITATION_TIMEOUT_MS: u64 = 300_000;
/// Elicitation 超时下界（毫秒）。
pub const MIN_MCP_ELICITATION_TIMEOUT_MS: u64 = 1_000;
/// Elicitation 超时上界（毫秒，1 小时）。
pub const MAX_MCP_ELICITATION_TIMEOUT_MS: u64 = 3_600_000;
/// 默认 MCP 会话重启退避基准（毫秒）。
pub const DEFAULT_MCP_RESTART_BASE_MS: u64 = 500;
/// MCP 会话重启退避基准下界（毫秒）。
pub const MIN_MCP_RESTART_BASE_MS: u64 = 50;
/// 默认 MCP 会话重启退避上限（毫秒）。
pub const DEFAULT_MCP_RESTART_MAX_MS: u64 = 30_000;
/// MCP 会话重启退避上限最大值（毫秒）。
pub const MAX_MCP_RESTART_MAX_MS: u64 = 600_000;
/// 订阅流重连的最小退避（毫秒）。
pub(crate) const MCP_SUBSCRIPTION_RETRY_MIN_MS: u64 = 1_000;
/// 订阅流重连的最大退避（毫秒）。
pub(crate) const MCP_SUBSCRIPTION_RETRY_MAX_MS: u64 = 30_000;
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
