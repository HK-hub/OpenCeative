//! 持久终端会话 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 终端会话快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalSessionDto {
    /// 终端会话标识。
    pub id: String,
    /// 关联会话标识。
    pub session_id: Option<String>,
    /// 显示名称。
    pub name: String,
    /// 实际启动的可执行文件。
    pub program: String,
    /// 启动参数。
    pub args: Vec<String>,
    /// 工作目录。
    pub cwd: String,
    /// 当前列数。
    pub cols: u16,
    /// 当前行数。
    pub rows: u16,
    /// 状态（running/exited/terminated/lost）。
    pub status: String,
    /// 退出码。
    pub exit_code: Option<i32>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 最近活动时间（UTC Unix 毫秒）。
    pub updated_at_ms: u64,
    /// 累计输出字节数。
    pub total_bytes: u64,
    /// 是否发生滚动截断。
    pub truncated: bool,
}

/// 启动终端会话参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalSpawnParams {
    /// 关联会话标识；为空表示宿主级终端。
    #[serde(default)]
    pub session_id: Option<String>,
    /// 显示名称。
    #[serde(default)]
    pub name: Option<String>,
    /// 可执行文件；为空时使用默认 shell。
    #[serde(default)]
    pub program: Option<String>,
    /// 结构化参数列表。
    #[serde(default)]
    pub args: Vec<String>,
    /// 工作目录；为空时使用 Core 进程当前目录。
    #[serde(default)]
    pub cwd: Option<String>,
    /// 初始列数。
    #[serde(default)]
    pub cols: Option<u16>,
    /// 初始行数。
    #[serde(default)]
    pub rows: Option<u16>,
}

/// 启动终端会话结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalSpawnResult {
    /// 新建会话快照。
    pub session: TerminalSessionDto,
}

/// 列出终端会话参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
pub struct TerminalListParams {
    /// 按关联会话过滤。
    #[serde(default)]
    pub session_id: Option<String>,
}

/// 列出终端会话结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalListResult {
    /// 会话列表。
    pub sessions: Vec<TerminalSessionDto>,
}

/// 写入终端输入参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalWriteParams {
    /// 终端会话标识。
    pub terminal_id: String,
    /// 输入字节的 base64 编码。
    pub data_base64: String,
}

/// 写入终端输入结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalWriteResult {
    /// 是否已接受写入。
    pub accepted: bool,
}

/// 读取终端输出参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalReadParams {
    /// 终端会话标识。
    pub terminal_id: String,
    /// 上次读取游标；省略时读取最早可用缓冲。
    #[serde(default)]
    pub after_cursor: Option<u64>,
    /// 单次最大返回字节数。
    #[serde(default)]
    pub max_bytes: Option<usize>,
}

/// 读取终端输出结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalReadResult {
    /// 输出字节的 base64 编码。
    pub data_base64: String,
    /// 下一次读取游标。
    pub next_cursor: u64,
    /// 累计输出总字节数。
    pub total_bytes: u64,
    /// 请求游标早于缓冲起点时为 true。
    pub truncated: bool,
    /// 会话状态。
    pub status: String,
    /// 退出码。
    pub exit_code: Option<i32>,
}

/// 调整终端尺寸参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalResizeParams {
    /// 终端会话标识。
    pub terminal_id: String,
    /// 列数。
    pub cols: u16,
    /// 行数。
    pub rows: u16,
}

/// 调整终端尺寸结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalResizeResult {
    /// 调整后的会话快照。
    pub session: TerminalSessionDto,
}

/// 终止或移除终端会话参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalIdParams {
    /// 终端会话标识。
    pub terminal_id: String,
}

/// 终止终端会话结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalKillResult {
    /// 是否由运行态转为终止态。
    pub changed: bool,
}

/// 移除终端会话结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalRemoveResult {
    /// 是否移除了会话记录。
    pub removed: bool,
}
