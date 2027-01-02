//! 持久化相关领域值对象。

use oc_protocol::{
    Compaction, MessageAttachment, MessageReasoningBlock, MessageRole, ToolCallSpec,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::harness::provider::CostSource;
use crate::harness::provider::ProviderToolCall;

/// 运行快照格式版本；加载未知版本时必须显式拒绝。
pub const RUN_SNAPSHOT_VERSION: u32 = 2;

/// 模型调用的业务类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelCallKind {
    /// 普通对话/工具循环模型调用。
    Conversation,
    /// 上下文压缩摘要模型调用。
    Compaction,
    /// Turn 后长期记忆自动提炼调用。
    MemoryExtraction,
    /// `/btw` 一次性侧问调用（不写入会话消息/事件）。
    SideQuestion,
}

impl ModelCallKind {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Compaction => "compaction",
            Self::MemoryExtraction => "memory_extraction",
            Self::SideQuestion => "side_question",
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "conversation" => Some(Self::Conversation),
            "compaction" => Some(Self::Compaction),
            "memory_extraction" => Some(Self::MemoryExtraction),
            "side_question" => Some(Self::SideQuestion),
            _ => None,
        }
    }
}

/// 一次模型调用的持久化账单明细。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCallRecord {
    /// 调用标识。
    pub id: String,
    /// 所属项目。
    pub project_id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 run；手动压缩时可为空。
    pub run_id: Option<String>,
    /// 所属 turn；手动压缩时可为空。
    pub turn_id: Option<String>,
    /// 调用类型。
    pub kind: ModelCallKind,
    /// Provider 协议/实现标识。
    pub provider: String,
    /// 模型标识。
    pub model: String,
    /// 输入 token。
    pub input_tokens: u64,
    /// 输出 token。
    pub output_tokens: u64,
    /// 缓存读取 token。
    pub cache_read_tokens: u64,
    /// 缓存写入 token。
    pub cache_write_tokens: u64,
    /// 输入估算成本（micro-USD）。
    pub input_cost_micros: u64,
    /// 输出估算成本（micro-USD）。
    pub output_cost_micros: u64,
    /// 总估算成本（micro-USD）。
    pub total_cost_micros: u64,
    /// 成本来源。
    pub cost_source: CostSource,
    /// 模型调用耗时（毫秒）。
    pub latency_ms: u64,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 账单汇总查询过滤条件。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CostQuery {
    /// 限定项目。
    pub project_id: Option<String>,
    /// 限定会话。
    pub session_id: Option<String>,
    /// 限定模型。
    pub model: Option<String>,
    /// 起始时间（含），UTC Unix 毫秒。
    pub from_ms: Option<u64>,
    /// 结束时间（不含），UTC Unix 毫秒。
    pub to_ms: Option<u64>,
}

/// 追加会话消息所需的领域输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDraft {
    /// 所属会话。
    pub session_id: String,
    /// 消息角色。
    pub role: MessageRole,
    /// 消息文本内容。
    pub content: String,
    /// 消息附带的多模态附件（用户附件或工具结果附件）。
    pub attachments: Vec<MessageAttachment>,
    /// 助手 reasoning 历史。
    pub reasoning: Vec<MessageReasoningBlock>,
    /// 助手工具调用。
    pub tool_calls: Vec<ToolCallSpec>,
    /// 工具结果关联的调用标识。
    pub tool_call_id: Option<String>,
}

impl MessageDraft {
    /// 创建普通文本消息草稿。
    pub fn text(
        session_id: impl Into<String>,
        role: MessageRole,
        content: impl Into<String>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            role,
            content: content.into(),
            attachments: Vec::new(),
            reasoning: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// 创建助手消息草稿，可携带 reasoning 与工具调用。
    pub fn assistant(
        session_id: impl Into<String>,
        content: impl Into<String>,
        reasoning: Vec<MessageReasoningBlock>,
        tool_calls: Vec<ToolCallSpec>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            role: MessageRole::Assistant,
            content: content.into(),
            attachments: Vec::new(),
            reasoning,
            tool_calls,
            tool_call_id: None,
        }
    }

    /// 创建工具结果消息草稿。
    pub fn tool(
        session_id: impl Into<String>,
        content: impl Into<String>,
        tool_call_id: impl Into<String>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            role: MessageRole::Tool,
            content: content.into(),
            attachments: Vec::new(),
            reasoning: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
        }
    }

    /// 替换消息附件；用户消息与工具结果消息可携带附件。
    pub fn with_attachments(mut self, attachments: Vec<MessageAttachment>) -> Self {
        self.attachments = attachments;
        self
    }
}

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
    /// 已预留/执行的工具调用次数。
    pub tool_calls: u32,
    /// 累计输入+输出 token。
    pub total_tokens: u64,
    /// 累计输出 token。
    pub output_tokens: u64,
    /// 累计估算成本（micro-USD）。
    pub cost_micros: u64,
    /// 尚未完成的工具调用列表，用于崩溃后判断是否需要人工确认。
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
        now_ms: u64,
    ) -> Self {
        Self {
            version: RUN_SNAPSHOT_VERSION,
            run_id: run_id.into(),
            session_id: session_id.into(),
            turn_id: turn_id.into(),
            phase: phase.into(),
            model_calls: 0,
            tool_calls: 0,
            total_tokens: 0,
            output_tokens: 0,
            cost_micros: 0,
            pending_tool_calls: Vec::new(),
            completed: false,
            failure_reason: None,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        }
    }

    /// 写入模型步数与待执行工具调用。
    pub fn with_model_calls(
        mut self,
        model_calls: u32,
        pending_tool_calls: Vec<ProviderToolCall>,
    ) -> Self {
        self.model_calls = model_calls;
        self.pending_tool_calls = pending_tool_calls;
        self
    }

    /// 写入预算用量快照。
    pub fn with_budget_usage(
        mut self,
        tool_calls: u32,
        total_tokens: u64,
        output_tokens: u64,
        cost_micros: u64,
    ) -> Self {
        self.tool_calls = tool_calls;
        self.total_tokens = total_tokens;
        self.output_tokens = output_tokens;
        self.cost_micros = cost_micros;
        self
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
    /// 已失败的投递尝试次数。
    pub attempts: u32,
    /// 最早可投递时间，UTC Unix 毫秒（退避重试使用）。
    pub available_at_ms: u64,
    /// 最近一次失败摘要（脱敏/截断；成功后保留用于审计）。
    pub last_error: Option<String>,
    /// 成功投递时间；为空表示尚未投递成功。
    pub dispatched_at_ms: Option<u64>,
    /// 进入死信时间；非空表示不再自动投递。
    pub dead_at_ms: Option<u64>,
}

/// 审批请求的持久化记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRecord {
    /// 审批请求标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 原始发起工具调用的会话（队友审批冒泡时指向 teammate 会话）。
    pub origin_session_id: Option<String>,
    /// 原始发起方的展示标签（例如 teammate 名称）。
    pub origin_label: Option<String>,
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
