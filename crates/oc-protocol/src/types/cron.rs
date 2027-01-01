//! Cron 定时任务管理 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 定时任务快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronScheduleDto {
    /// 调度标识。
    pub id: String,
    /// 绑定会话。
    pub session_id: String,
    /// 任务名称。
    pub name: String,
    /// 5 字段 cron 表达式。
    pub cron_expression: String,
    /// IANA 时区。
    pub timezone: String,
    /// 注入提示词。
    pub prompt: String,
    /// 是否周期任务。
    pub recurring: bool,
    /// 状态（active/paused/done）。
    pub status: String,
    /// 下一次触发时间。
    pub next_run_at_ms: Option<u64>,
    /// 过期时间。
    pub expires_at_ms: Option<u64>,
    /// 最近完成时间。
    pub last_run_at_ms: Option<u64>,
    /// 最近结果。
    pub last_outcome: Option<String>,
    /// 最近失败原因。
    pub last_error: Option<String>,
    /// 累计执行次数。
    pub run_count: u32,
    /// 创建时间。
    pub created_at_ms: u64,
    /// 更新时间。
    pub updated_at_ms: u64,
}

/// `cron.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronListParams {
    /// 会话标识。
    pub session_id: String,
}

/// `cron.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronListResult {
    /// 调度列表。
    pub schedules: Vec<CronScheduleDto>,
}

/// `cron.delete` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronDeleteParams {
    /// 会话标识。
    pub session_id: String,
    /// 调度标识。
    pub schedule_id: String,
}

/// `cron.delete` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronDeleteResult {
    /// 是否删除。
    pub deleted: bool,
}

/// `cron.pause` / `cron.resume` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronControlParams {
    /// 会话标识。
    pub session_id: String,
    /// 调度标识。
    pub schedule_id: String,
}

/// `cron.pause` / `cron.resume` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronScheduleResult {
    /// 操作后的调度快照。
    pub schedule: CronScheduleDto,
}

/// `cron.update` 请求参数；仅更新提供的字段并重算下次触发时间。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronUpdateParams {
    /// 会话标识。
    pub session_id: String,
    /// 调度标识。
    pub schedule_id: String,
    /// 可选新 5 字段 cron 表达式。
    #[serde(default)]
    pub cron: Option<String>,
    /// 可选新提示词。
    #[serde(default)]
    pub prompt: Option<String>,
    /// 可选新周期标记。
    #[serde(default)]
    pub recurring: Option<bool>,
    /// 可选新 IANA 时区。
    #[serde(default)]
    pub timezone: Option<String>,
    /// 可选新名称。
    #[serde(default)]
    pub name: Option<String>,
}

/// `cron.update` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronUpdateResult {
    /// 更新后的调度快照。
    pub schedule: CronScheduleDto,
}

/// `cron.run_now` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronRunNowParams {
    /// 会话标识。
    pub session_id: String,
    /// 调度标识。
    pub schedule_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
}

/// `cron.run_now` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CronRunNowResult {
    /// 执行状态（succeeded/failed/cancelled/skipped_busy）。
    pub status: String,
    /// 关联 turn 标识。
    pub turn_id: Option<String>,
    /// 关联 run 标识。
    pub run_id: Option<String>,
    /// 失败原因。
    pub error: Option<String>,
}
