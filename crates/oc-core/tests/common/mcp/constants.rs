//! MCP 测试夹具常量。

use std::time::Duration;

/// 测试默认客户端版本。
pub const TEST_CLIENT_VERSION: &str = "0.1.0";
/// 测试默认请求/握手超时（毫秒）。
pub const TEST_TIMEOUT_MS: u64 = 5_000;
/// JSON-RPC 方法不存在错误码。
pub const RPC_METHOD_NOT_FOUND: i64 = -32_601;
/// JSON-RPC 参数非法错误码。
pub const RPC_INVALID_PARAMS: i64 = -32_602;
/// 双工流缓冲区大小（字节）。
pub(super) const DUPLEX_BUFFER_BYTES: usize = 64 * 1024;
/// 等待 mock 收到指定消息的最大轮询次数。
pub(super) const WAIT_ATTEMPTS: usize = 200;
/// 等待 mock 收到指定消息的轮询间隔。
pub(super) const WAIT_INTERVAL: Duration = Duration::from_millis(10);
