//! 持久终端会话的数据类型、常量与错误。

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 单进程允许同时存活的终端会话硬上限，避免本地资源被无限占用。
pub const MAX_TERMINAL_SESSIONS: usize = 16;
/// 默认滚动缓冲字节数（可由 `tools.command_pty_max_capture_bytes` 覆盖）。
pub const DEFAULT_TERMINAL_SESSION_SCROLLBACK_BYTES: usize = 1_048_576;
/// 滚动缓冲最小值（字节）。
pub const MIN_TERMINAL_SESSION_SCROLLBACK_BYTES: usize = 4_096;
/// 滚动缓冲硬上限（字节）。
pub const MAX_TERMINAL_SESSION_SCROLLBACK_BYTES: usize = 64 * 1024 * 1024;
/// 单次写入终端输入的最大字节数（保证 RPC 帧不超过本地 IPC 上限）。
pub const MAX_TERMINAL_WRITE_BYTES: usize = 1024 * 1024;

/// 终端会话异步结果类型。
pub type TerminalFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 终端会话生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TerminalSessionStatus {
    /// 进程仍在运行。
    #[default]
    Running,
    /// 进程已正常退出或异常退出，`exit_code` 可能为空（被信号终止）。
    Exited,
    /// 会话被显式终止。
    Terminated,
    /// Core 重启且无法重新附着到原会话（仅持久化恢复模式可能出现）。
    Lost,
}

impl TerminalSessionStatus {
    /// 返回协议稳定的状态字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Terminated => "terminated",
            Self::Lost => "lost",
        }
    }
}

/// 启动终端会话的请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSpawnRequest {
    /// 关联的会话标识；为空表示宿主级终端。
    #[serde(default)]
    pub session_id: Option<String>,
    /// 可选显示名称。
    #[serde(default)]
    pub name: Option<String>,
    /// 可执行文件；为空时使用配置中心解析的默认 shell。
    #[serde(default)]
    pub program: Option<String>,
    /// 参数列表（结构化 argv，禁止拼接 shell 字符串）。
    #[serde(default)]
    pub args: Vec<String>,
    /// 工作目录；为空时使用调用方当前目录。
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    /// 初始列数；为空时使用 `tools.command_pty_cols`。
    #[serde(default)]
    pub cols: Option<u16>,
    /// 初始行数；为空时使用 `tools.command_pty_rows`。
    #[serde(default)]
    pub rows: Option<u16>,
}

/// 终端会话快照（不含输出正文）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSessionInfo {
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
    /// 生命周期状态。
    pub status: TerminalSessionStatus,
    /// 退出码（仅已退出且非信号终止时存在）。
    pub exit_code: Option<i32>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 最近活动时间（UTC Unix 毫秒）。
    pub updated_at_ms: u64,
    /// 写入滚动缓冲的累计总字节数（绝对游标）。
    pub total_bytes: u64,
    /// 是否已发生滚动丢弃（早期输出已被覆盖）。
    pub truncated: bool,
}

/// 游标增量读取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalOutputChunk {
    /// 本次返回的原始字节（可能包含终端控制序列）。
    pub data: Vec<u8>,
    /// 下一次读取应使用的游标。
    pub next_cursor: u64,
    /// 累计总字节数。
    pub total_bytes: u64,
    /// 请求游标早于滚动缓冲起点时为 true，`data` 从最早可用位置开始。
    pub truncated: bool,
    /// 读取时会话状态。
    pub status: TerminalSessionStatus,
    /// 读取时退出码。
    pub exit_code: Option<i32>,
}

/// 终端会话错误。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TerminalSessionError {
    /// 请求参数非法。
    #[error("终端会话请求无效：{0}")]
    InvalidRequest(String),
    /// 会话不存在。
    #[error("终端会话不存在：{0}")]
    NotFound(String),
    /// 会话数量达到上限。
    #[error("终端会话数量已达上限：{0}")]
    TooManySessions(usize),
    /// 会话已结束或输入通道已关闭。
    #[error("终端会话已关闭：{0}")]
    Closed(String),
    /// 输入队列已满，进程可能未读取输入。
    #[error("终端会话输入队列已满")]
    InputQueueFull,
    /// PTY 启动失败或 IO 错误。
    #[error("终端会话 IO 错误：{0}")]
    Io(String),
    /// 守护进程协议或传输错误。
    #[error("终端守护进程错误：{0}")]
    Daemon(String),
}
