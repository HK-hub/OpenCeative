//! 后台任务领域值对象：状态、快照、增量输出。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// 后台任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundStatus {
    /// 运行中。
    Running,
    /// 正常退出。
    Succeeded,
    /// 非零退出或被信号终止且非显式 kill。
    Failed,
    /// 被显式终止。
    Killed,
}

impl BackgroundStatus {
    /// 稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Killed => "killed",
        }
    }

    /// 是否已是终态。
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Running)
    }
}

/// 启动后台任务的请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundStartRequest {
    /// 所属会话。
    pub session_id: String,
    /// 可执行文件。
    pub program: String,
    /// 参数列表。
    pub args: Vec<String>,
    /// 工作目录。
    pub cwd: PathBuf,
}

/// 后台任务快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTaskSnapshot {
    /// 任务标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 命令行展示（program + args）。
    pub command: String,
    /// 状态。
    pub status: BackgroundStatus,
    /// 退出码（终态时可能为空，例如被信号终止）。
    pub exit_code: Option<i32>,
    /// 开始时间（毫秒）。
    pub started_at_ms: u64,
    /// 结束时间（毫秒）。
    pub finished_at_ms: Option<u64>,
    /// 已产生输出总字节数（含已被环形缓冲丢弃的部分）。
    pub total_bytes: u64,
    /// 是否发生过输出丢弃。
    pub output_truncated: bool,
}

/// 一次增量输出读取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundOutput {
    /// 任务快照。
    pub snapshot: BackgroundTaskSnapshot,
    /// 本次读取到的输出文本（UTF-8 宽松解码）。
    pub content: String,
    /// 下次读取应传入的偏移。
    pub next_offset: u64,
    /// 是否因环形缓冲丢弃了所请求偏移之前的数据。
    pub lost_prefix: bool,
}
