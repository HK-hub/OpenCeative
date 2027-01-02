//! 会话摘要投影 DTO：由只追加会话事件折叠得到的读模型。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 由会话事件日志投影得到的会话摘要读模型。
///
/// 所有计数字段均由 `EventKind` 事件确定性折叠得到，
/// 可通过事件日志完整重建；`last_event_seq` 是投影对应的最后事件水位。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionSummary {
    /// 会话标识。
    pub session_id: String,
    /// 会话标题（来自 `SessionCreated` 事件）。
    pub title: String,
    /// 会话工作目录。
    pub cwd: String,
    /// 父会话标识；顶层会话为 `None`。
    pub parent_session_id: Option<String>,
    /// 最近一次 controller 租约持有者。
    pub controller_client_id: Option<String>,
    /// 最近一次 controller 租约 epoch。
    pub controller_lease_epoch: u64,
    /// 已折叠的最后一条事件序号（投影水位）。
    pub last_event_seq: u64,
    /// 已启动 turn 数。
    pub turns_started: u64,
    /// 已完成 turn 数。
    pub turns_completed: u64,
    /// 已失败 turn 数。
    pub turns_failed: u64,
    /// 已取消 turn 数。
    pub turns_cancelled: u64,
    /// 助手消息事件数。
    pub assistant_messages: u64,
    /// 工具调用开始事件数。
    pub tool_calls_started: u64,
    /// 工具调用完成事件数。
    pub tool_calls_completed: u64,
    /// 工具调用失败数（完成状态不是 `ok`）。
    pub tool_calls_failed: u64,
    /// 审批请求事件数。
    pub approvals_requested: u64,
    /// 审批已决事件数。
    pub approvals_resolved: u64,
    /// 上下文压缩事件数。
    pub compactions: u64,
    /// 错误恢复尝试事件数。
    pub recovery_attempts: u64,
    /// 已启动子代理数。
    pub subagents_started: u64,
    /// 已结束子代理数。
    pub subagents_completed: u64,
    /// 会话摘要首次折叠时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近一次折叠事件的时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
    /// 最近一次成功模型步的 Provider 输入 token 数（上下文真实占用）。
    #[serde(default)]
    pub last_context_tokens: u64,
    /// 会话累计 Provider 输入 token 数。
    #[serde(default)]
    pub input_tokens_total: u64,
    /// 会话累计 Provider 输出 token 数。
    #[serde(default)]
    pub output_tokens_total: u64,
    /// 会话累计缓存读取输入 token 数。
    #[serde(default)]
    pub cache_read_tokens_total: u64,
    /// 会话累计缓存写入输入 token 数。
    #[serde(default)]
    pub cache_write_tokens_total: u64,
    /// 最近一次 `StepStarted` 使用的模型标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_model: Option<String>,
}

/// `session.summary` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionSummaryResult {
    /// 会话摘要投影。
    pub summary: SessionSummary,
}
