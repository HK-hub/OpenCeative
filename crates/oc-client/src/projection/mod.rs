//! 共享会话事件投影：把持久事件、瞬时增量与快照折叠为客户端可渲染状态。
//!
//! 该模块不依赖任何 UI 框架；TUI 与未来客户端复用同一套投影规则，
//! 避免各客户端重复实现流式合并、去重、desync 重建与审批/提问对账逻辑。

mod reducer;

use oc_protocol::{
    ApprovalRequest, MessageAttachment, MessageNode, MessageRole, PendingQuestion, Session,
    SessionSummary,
};

pub use reducer::ProjectionDirty;

/// 当前连接阶段（客户端 UI 用于显示重连状态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionPhase {
    /// 已连接并可交互。
    #[default]
    Connected,
    /// 连接断开，正在重连。
    Reconnecting,
}

/// 工具调用卡片状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCallStatus {
    /// 正在执行。
    Running,
    /// 已成功完成。
    Completed,
    /// 执行失败。
    Failed,
    /// 已取消或未开始。
    Cancelled,
}

impl ToolCallStatus {
    /// 从 Core 事件状态字符串解析。
    pub fn parse(raw: &str) -> Self {
        match raw {
            "ok" | "completed" | "cached" => Self::Completed,
            "cancelled" | "not_started" => Self::Cancelled,
            "error" | "failed" | "outcome_unknown" => Self::Failed,
            _ => Self::Running,
        }
    }
}

/// 转录条目（按时间顺序渲染的消息/工具/系统提示）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptItem {
    /// 用户消息。
    User {
        /// 消息标识。
        id: String,
        /// 文本内容。
        content: String,
        /// 附件。
        attachments: Vec<MessageAttachment>,
    },
    /// 助手消息。
    Assistant {
        /// 消息标识（持久消息 id 或事件派生 id）。
        id: String,
        /// 文本内容。
        content: String,
    },
    /// 工具调用卡片。
    Tool {
        /// 工具调用标识。
        call_id: String,
        /// 工具名。
        name: String,
        /// 参数 JSON 文本（来自流式增量或历史消息）。
        arguments: String,
        /// 工具结果文本（来自历史工具消息）。
        result: Option<String>,
        /// 当前状态。
        status: ToolCallStatus,
    },
    /// 系统提示（压缩、恢复、取消等）。
    Notice {
        /// 文本。
        text: String,
    },
    /// 错误提示。
    Error {
        /// 文本。
        text: String,
    },
}

/// 正在流式生成的工具调用参数草稿。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolCallDraft {
    /// Provider 工具调用序号。
    pub index: usize,
    /// 调用标识。
    pub call_id: String,
    /// 工具名（若增量已携带）。
    pub name: String,
    /// 已累积的参数 JSON 文本。
    pub arguments: String,
}

/// 当前模型尝试的流式草稿（持久消息到达或 `StreamReset` 时清空）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamingDraft {
    /// 所属 run。
    pub run_id: Option<String>,
    /// 所属 turn。
    pub turn_id: Option<String>,
    /// 已累积文本。
    pub text: String,
    /// 按块序号累积的 reasoning 文本。
    pub reasoning: Vec<String>,
    /// 工具调用参数草稿。
    pub tool_calls: Vec<ToolCallDraft>,
}

impl StreamingDraft {
    /// 清空草稿（保留结构）。
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// 是否没有任何可渲染内容。
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
            && self.reasoning.iter().all(String::is_empty)
            && self
                .tool_calls
                .iter()
                .all(|draft| draft.arguments.is_empty())
    }

    /// 当前活动 turn 标识（若已建立）。
    pub fn turn_key(&self) -> Option<(&str, &str)> {
        match (self.run_id.as_deref(), self.turn_id.as_deref()) {
            (Some(run_id), Some(turn_id)) => Some((run_id, turn_id)),
            _ => None,
        }
    }
}

/// 当前活动 turn。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveTurn {
    /// run 标识。
    pub run_id: String,
    /// turn 标识。
    pub turn_id: String,
}

/// 上下文与累计 token 用量（来自持久事件或 `session.summary`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextUsage {
    /// 最近一次成功模型步的 Provider 输入 token 数（上下文真实占用）。
    pub last_context_tokens: u64,
    /// 会话累计 Provider 输入 token 数。
    pub input_tokens_total: u64,
    /// 会话累计 Provider 输出 token 数。
    pub output_tokens_total: u64,
    /// 会话累计缓存读取输入 token 数。
    pub cache_read_tokens_total: u64,
    /// 会话累计缓存写入输入 token 数。
    pub cache_write_tokens_total: u64,
    /// 最近一次模型步使用的模型标识。
    pub last_model: Option<String>,
}

impl ContextUsage {
    /// 由会话摘要读模型初始化（打开会话或重连时使用）。
    pub fn from_summary(summary: &SessionSummary) -> Self {
        Self {
            last_context_tokens: summary.last_context_tokens,
            input_tokens_total: summary.input_tokens_total,
            output_tokens_total: summary.output_tokens_total,
            cache_read_tokens_total: summary.cache_read_tokens_total,
            cache_write_tokens_total: summary.cache_write_tokens_total,
            last_model: summary.last_model.clone(),
        }
    }
}

/// 单个会话的客户端投影状态。
#[derive(Debug, Clone, Default)]
pub struct SessionProjection {
    /// 会话元数据（会话打开后由 `session.get` 填充）。
    pub session: Option<Session>,
    /// 已应用的最后持久事件序号。
    pub last_seq: u64,
    /// 转录条目。
    pub transcript: Vec<TranscriptItem>,
    /// 当前流式草稿。
    pub streaming: StreamingDraft,
    /// 待处理审批（由 `approval.list` 对账刷新）。
    pub approvals: Vec<ApprovalRequest>,
    /// 待回答问题组（由 `question.list` 对账刷新）。
    pub questions: Vec<PendingQuestion>,
    /// 当前活动 turn。
    pub active_turn: Option<ActiveTurn>,
    /// 上下文与累计 token 用量。
    pub usage: ContextUsage,
    /// 连接阶段。
    pub connection: ConnectionPhase,
}

impl SessionProjection {
    /// 创建空投影。
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置连接阶段。
    pub fn set_connection(&mut self, phase: ConnectionPhase) {
        self.connection = phase;
    }

    /// 是否正在运行 turn。
    pub fn is_turn_active(&self) -> bool {
        self.active_turn.is_some()
    }

    /// 以快照重建会话状态（打开会话、重连或 desync 后调用）。
    pub fn rebuild_from_snapshot(
        &mut self,
        session: Session,
        messages: &[MessageNode],
        approvals: Vec<ApprovalRequest>,
        questions: Vec<PendingQuestion>,
        last_seq: u64,
    ) {
        self.session = Some(session);
        self.transcript = build_transcript(messages);
        self.streaming.clear();
        self.approvals = approvals;
        self.questions = questions;
        self.last_seq = last_seq;
        self.active_turn = None;
        self.usage = ContextUsage::default();
    }

    /// 用最新消息快照刷新转录（保留活动 turn 与流式草稿）。
    pub fn refresh_transcript(&mut self, messages: &[MessageNode]) {
        self.transcript = build_transcript(messages);
    }

    /// 用最新审批列表刷新待处理项。
    pub fn set_approvals(&mut self, approvals: Vec<ApprovalRequest>) {
        self.approvals = approvals;
    }

    /// 用最新问题列表刷新待处理项。
    pub fn set_questions(&mut self, questions: Vec<PendingQuestion>) {
        self.questions = questions;
    }

    /// 用会话摘要中的累计用量初始化/重置投影。
    pub fn apply_summary(&mut self, summary: &SessionSummary) {
        self.usage = ContextUsage::from_summary(summary);
    }
}

/// 将活动时间线消息投影为转录条目。
pub fn build_transcript(messages: &[MessageNode]) -> Vec<TranscriptItem> {
    let mut items = Vec::new();
    for message in messages {
        match message.role {
            MessageRole::User => items.push(TranscriptItem::User {
                id: message.id.clone(),
                content: message.content.clone(),
                attachments: message.attachments.clone(),
            }),
            MessageRole::Assistant => {
                if !message.content.is_empty() {
                    items.push(TranscriptItem::Assistant {
                        id: message.id.clone(),
                        content: message.content.clone(),
                    });
                }
                for call in &message.tool_calls {
                    items.push(TranscriptItem::Tool {
                        call_id: call.id.clone(),
                        name: call.name.clone(),
                        arguments: call.arguments.clone(),
                        result: None,
                        status: ToolCallStatus::Running,
                    });
                }
            }
            MessageRole::Tool => {
                let call_id = message.tool_call_id.clone().unwrap_or_default();
                if let Some(item) = items.iter_mut().find_map(|item| match item {
                    TranscriptItem::Tool {
                        call_id: existing,
                        result,
                        status,
                        ..
                    } if *existing == call_id => Some((result, status)),
                    _ => None,
                }) {
                    *item.0 = Some(message.content.clone());
                    *item.1 = ToolCallStatus::Completed;
                } else {
                    items.push(TranscriptItem::Tool {
                        call_id,
                        name: "tool".to_owned(),
                        arguments: String::new(),
                        result: Some(message.content.clone()),
                        status: ToolCallStatus::Completed,
                    });
                }
            }
            MessageRole::System => {}
        }
    }
    items
}
