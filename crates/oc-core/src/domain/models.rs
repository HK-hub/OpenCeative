//! 持久化相关领域值对象。

use oc_protocol::Compaction;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::harness::provider::ProviderToolCall;

/// 运行快照格式版本；加载未知版本时必须显式拒绝。
pub const RUN_SNAPSHOT_VERSION: u32 = 1;

/// 可恢复的 Agent run 快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSnapshot {
    /// 快照格式版本。
    pub version: u32,
    /// 所属 run。
    pub run_id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 状态机阶段名称。
    pub phase: String,
    /// 已消耗的模型调用次数。
    pub model_calls: u32,
    /// 尚未完成的工具调用列表，用于崩溃后判断是否需要人工确认。
    #[serde(default)]
    pub pending_tool_calls: Vec<ProviderToolCall>,
    /// 运行是否已进入终态。
    pub completed: bool,
    /// 终态失败原因或恢复原因；不得包含敏感内容。
    pub failure_reason: Option<String>,
    /// 首次创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

impl RunSnapshot {
    /// 创建处于运行中状态的新快照。
    pub fn new(
        run_id: impl Into<String>,
        session_id: impl Into<String>,
        turn_id: impl Into<String>,
        phase: impl Into<String>,
        model_calls: u32,
        pending_tool_calls: Vec<ProviderToolCall>,
        now_ms: u64,
    ) -> Self {
        Self {
            version: RUN_SNAPSHOT_VERSION,
            run_id: run_id.into(),
            session_id: session_id.into(),
            turn_id: turn_id.into(),
            phase: phase.into(),
            model_calls,
            pending_tool_calls,
            completed: false,
            failure_reason: None,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        }
    }

    /// 返回带终态标记的副本。
    pub fn finish(mut self, failure_reason: Option<String>, now_ms: u64) -> Self {
        self.completed = true;
        self.failure_reason = failure_reason;
        self.updated_at_ms = now_ms;
        self
    }
}

/// 溢出内容引用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpillRef {
    /// 溢出内容标识。
    pub id: String,
    /// 保存的字符总数。
    pub chars: usize,
}

/// Outbox 中的待投递事件。
#[derive(Debug, Clone, PartialEq)]
pub struct OutboxEvent {
    /// 单调递增的 Outbox 主键。
    pub id: i64,
    /// 事件主题。
    pub topic: String,
    /// 事件载荷。
    pub payload: Value,
    /// 入队时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 审批请求的持久化记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRecord {
    /// 审批请求标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 run。
    pub run_id: Option<String>,
    /// 所属 turn。
    pub turn_id: Option<String>,
    /// 关联的 Provider 工具调用标识。
    pub tool_call_id: String,
    /// 工具名称。
    pub tool_name: Option<String>,
    /// 工具调用序号。
    pub call_index: Option<u32>,
    /// 规范化参数摘要。
    pub arguments_digest: Option<String>,
    /// 风险等级文本。
    pub risk: String,
    /// 供人阅读的审批摘要。
    pub summary: String,
    /// 过期时间，UTC Unix 毫秒。
    pub expires_at_ms: Option<u64>,
    /// 审批决定文本；未决时为 `None`。
    pub decision: Option<String>,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 审批持久化解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalResolution {
    /// 成功写入决定。
    Resolved,
    /// 会话不匹配或审批不存在。
    NotFound,
    /// 已超过过期时间。
    Expired,
    /// 已经处理过。
    AlreadyResolved,
}

/// 压缩记录及关联元数据。
#[derive(Debug, Clone, PartialEq)]
pub struct CompactionRecord {
    /// 压缩摘要与投影信息。
    pub compaction: Compaction,
    /// 压缩前上下文 token 估算。
    pub tokens_before: u64,
    /// 生成摘要使用的模型。
    pub model: Option<String>,
    /// 生成摘要时的提示词版本。
    pub prompt_version: Option<String>,
    /// 实际消耗用量。
    pub usage: Option<Value>,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}
