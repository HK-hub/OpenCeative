//! 执行环境数据类型、错误与执行句柄。

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

const KIND_NATIVE: &str = "native";
const KIND_SANDBOXED: &str = "sandboxed";

/// 取消信号类型；后续可替换为跨服务 CancelToken 抽象。
pub type CancelToken = watch::Receiver<bool>;

/// 执行环境异步结果类型。
pub type ExecutionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 执行环境种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionEnvironmentKind {
    /// 真实本机环境（默认）。
    Native,
    /// 受控沙箱环境。
    Sandboxed,
}

impl ExecutionEnvironmentKind {
    /// 转为配置值字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => KIND_NATIVE,
            Self::Sandboxed => KIND_SANDBOXED,
        }
    }

    /// 从配置值解析环境种类。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            KIND_NATIVE => Some(Self::Native),
            KIND_SANDBOXED => Some(Self::Sandboxed),
            _ => None,
        }
    }
}

/// 执行环境能力声明；调用方据此判断隔离能力与是否可用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionCapabilities {
    /// 环境种类。
    pub kind: ExecutionEnvironmentKind,
    /// 当前环境是否可用。
    pub available: bool,
    /// 是否提供进程隔离。
    pub process_isolation: bool,
    /// 是否提供文件系统隔离。
    pub filesystem_isolation: bool,
    /// 是否提供网络隔离。
    pub network_isolation: bool,
    /// 是否支持 PTY。
    pub pty_supported: bool,
}

/// PTY 默认列数。
pub const DEFAULT_TERMINAL_COLS: u16 = 80;
/// PTY 默认行数。
pub const DEFAULT_TERMINAL_ROWS: u16 = 24;
/// PTY 允许的最大单边尺寸（列/行）。
pub const MAX_TERMINAL_DIMENSION: u16 = 4_096;
/// PTY 输出默认捕获上限（字节）。
pub const DEFAULT_PTY_CAPTURE_BYTES: usize = 8 * 1024 * 1024;
/// PTY 输出捕获下限（字节）。
pub const MIN_PTY_CAPTURE_BYTES: usize = 1_024;
/// PTY 输出捕获硬上限（字节），避免单个终端会话耗尽内存。
pub const MAX_PTY_CAPTURE_BYTES: usize = 64 * 1024 * 1024;

/// 终端尺寸（字符单元格）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    /// 列数。
    pub cols: u16,
    /// 行数。
    pub rows: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            cols: DEFAULT_TERMINAL_COLS,
            rows: DEFAULT_TERMINAL_ROWS,
        }
    }
}

impl TerminalSize {
    /// 校验并构造终端尺寸（1..=4096）。
    pub fn new(cols: u16, rows: u16) -> Result<Self, ExecutionEnvironmentError> {
        let size = Self { cols, rows };
        size.validate()?;
        Ok(size)
    }

    /// 校验终端尺寸范围。
    pub fn validate(self) -> Result<(), ExecutionEnvironmentError> {
        if self.cols == 0
            || self.rows == 0
            || self.cols > MAX_TERMINAL_DIMENSION
            || self.rows > MAX_TERMINAL_DIMENSION
        {
            return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                "终端尺寸必须在 1..={MAX_TERMINAL_DIMENSION} 范围内（cols={}, rows={}）",
                self.cols, self.rows
            )));
        }
        Ok(())
    }
}

/// 执行模式：pipe 或 PTY 交互终端。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExecutionMode {
    /// 普通管道模式（默认）。
    #[default]
    Pipe,
    /// PTY 模式，附带初始终端尺寸。
    Pty(TerminalSize),
}

/// 一次执行请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionRequest {
    /// 可执行文件。
    pub program: String,
    /// 参数列表。
    pub args: Vec<String>,
    /// 工作目录。
    pub cwd: PathBuf,
    /// 超时时间（毫秒）；`None` 表示不设执行超时（后台任务等由调用方控制生命周期的场景）。
    pub timeout_ms: Option<u64>,
    /// 执行模式（pipe/pty）。
    pub mode: ExecutionMode,
    /// PTY 输出内存捕获上限（字节）；pipe 模式当前忽略该值。
    pub max_output_bytes: usize,
}

/// 已校验、可执行的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedExecution {
    /// 校验后的请求内容。
    pub request: ExecutionRequest,
}

/// 命令执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutput {
    /// 是否成功退出。
    pub success: bool,
    /// 退出码。
    pub exit_code: Option<i32>,
    /// 标准输出。
    pub stdout: String,
    /// 标准错误。
    pub stderr: String,
}

/// 执行环境错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExecutionEnvironmentError {
    /// 请求参数无效。
    #[error("执行请求无效：{0}")]
    InvalidRequest(String),
    /// 环境不可用（如 sandboxed 尚未实现）。
    #[error("执行环境不可用：{0}")]
    Unavailable(String),
    /// 未知环境种类。
    #[error("未知执行环境：{0}")]
    UnknownEnvironment(String),
    /// 执行 I/O 错误。
    #[error("执行 I/O 错误：{0}")]
    Io(String),
    /// 执行超时。
    #[error("命令执行超时（{0}ms）")]
    Timeout(u64),
    /// 执行被取消。
    #[error("命令执行已取消")]
    Cancelled,
    /// 当前执行模式不支持该操作（例如对 pipe 句柄调用 resize）。
    #[error("当前执行模式不支持该操作：{0}")]
    UnsupportedOperation(&'static str),
}
