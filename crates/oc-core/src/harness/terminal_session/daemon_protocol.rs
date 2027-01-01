//! 终端守护进程的行分隔 JSON 协议（仅本地 IPC，不进入公开协议）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::TerminalSessionStatus;

/// 健康检查方法。
pub(super) const METHOD_PING: &str = "ping";
/// 启动会话方法。
pub(super) const METHOD_SPAWN: &str = "spawn";
/// 写入标准输入方法。
pub(super) const METHOD_WRITE: &str = "write";
/// 读取增量输出方法。
pub(super) const METHOD_READ: &str = "read";
/// 调整终端尺寸方法。
pub(super) const METHOD_RESIZE: &str = "resize";
/// 列出会话方法。
pub(super) const METHOD_LIST: &str = "list";
/// 终止会话方法。
pub(super) const METHOD_TERMINATE: &str = "terminate";
/// 移除会话方法。
pub(super) const METHOD_REMOVE: &str = "remove";

/// 守护进程最大单帧字节数（覆盖最大滚动缓冲读取的 base64 编码）。
pub(super) const MAX_DAEMON_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// 请求帧。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct DaemonRequest {
    /// 请求标识，响应原样回传。
    pub(super) id: u64,
    /// 方法名。
    pub(super) method: String,
    /// 方法参数（JSON）。
    #[serde(default)]
    pub(super) params: Value,
}

/// 响应帧。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct DaemonResponse {
    /// 对应请求标识。
    pub(super) id: u64,
    /// 成功结果。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) result: Option<Value>,
    /// 错误信息。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) error: Option<String>,
}

/// 写入参数。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct WriteParams {
    /// 终端会话标识。
    pub(super) terminal_id: String,
    /// 标准输入字节的 base64 编码。
    pub(super) data_base64: String,
}

/// 读取参数。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ReadParams {
    /// 终端会话标识。
    pub(super) terminal_id: String,
    /// 读取游标。
    #[serde(default)]
    pub(super) after_cursor: Option<u64>,
    /// 单次最大字节数。
    #[serde(default)]
    pub(super) max_bytes: Option<usize>,
}

/// 读取结果（字节使用 base64 编码）。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ReadResult {
    /// 本次输出字节的 base64 编码。
    pub(super) data_base64: String,
    /// 下一次读取游标。
    pub(super) next_cursor: u64,
    /// 累计总字节数。
    pub(super) total_bytes: u64,
    /// 是否发生截断。
    pub(super) truncated: bool,
    /// 会话状态。
    pub(super) status: TerminalSessionStatus,
    /// 退出码。
    pub(super) exit_code: Option<i32>,
}

/// 调整尺寸参数。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ResizeParams {
    /// 终端会话标识。
    pub(super) terminal_id: String,
    /// 列数。
    pub(super) cols: u16,
    /// 行数。
    pub(super) rows: u16,
}

/// 会话标识参数。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct TerminalIdParams {
    /// 终端会话标识。
    pub(super) terminal_id: String,
}

/// 列表参数。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ListParams {
    /// 关联会话过滤条件。
    #[serde(default)]
    pub(super) session_id: Option<String>,
}
