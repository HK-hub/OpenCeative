//! 后台任务管理 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 后台任务快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundTaskDto {
    /// 任务标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 命令行展示。
    pub command: String,
    /// 状态。
    pub status: String,
    /// 退出码。
    pub exit_code: Option<i32>,
    /// 开始时间。
    pub started_at_ms: u64,
    /// 结束时间。
    pub finished_at_ms: Option<u64>,
    /// 输出总字节数。
    pub total_bytes: u64,
    /// 输出是否截断。
    pub output_truncated: bool,
}

/// `background.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundListParams {
    /// 会话标识。
    pub session_id: String,
}

/// `background.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundListResult {
    /// 后台任务列表。
    pub tasks: Vec<BackgroundTaskDto>,
}

/// `background.output` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundOutputParams {
    /// 任务标识。
    pub id: String,
    /// 起始输出偏移。
    #[serde(default)]
    pub offset: u64,
}

/// `background.output` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundOutputResult {
    /// 任务快照。
    pub task: BackgroundTaskDto,
    /// 本次读取内容。
    pub content: String,
    /// 下次读取偏移。
    pub next_offset: u64,
    /// 是否因环形缓冲丢失前缀。
    pub lost_prefix: bool,
}

/// `background.kill` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundKillParams {
    /// 任务标识。
    pub id: String,
}

/// `background.kill` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundKillResult {
    /// 是否找到并发出终止信号。
    pub killed: bool,
}
