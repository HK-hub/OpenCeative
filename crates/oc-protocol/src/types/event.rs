//! 会话事件流协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Core 发出的只追加会话事件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// 会话元数据与工作目录已创建。
    SessionCreated,
    /// 会话元数据已更新（标题、工作模式或 Agent Profile）。
    SessionUpdated,
    /// 客户端已取得 active controller 租约。
    ControllerClaimed,
    /// Active controller 已释放租约。
    ControllerReleased,
    /// Active controller 已将租约移交给另一客户端。
    ControllerTransferred,
    /// 已启动一轮 Agent turn。
    TurnStarted,
    /// 已开始一个逻辑 Agent Step（一次模型请求及其工具批次）。
    StepStarted,
    /// 一个逻辑 Agent Step 已结束（模型答复或工具批次完成/失败/取消）。
    StepEnded,
    /// 模型返回了助手消息。
    AssistantMessage,
    /// 工具开始执行。
    ToolCallStarted,
    /// 工具执行完成或失败。
    ToolCallCompleted,
    /// 需要人审批高风险工具调用。
    ApprovalRequested,
    /// 人已对审批请求作出决定。
    ApprovalResolved,
    /// Turn 已正常完成。
    TurnCompleted,
    /// Turn 因错误失败。
    TurnFailed,
    /// Turn 被用户或调度器取消。
    TurnCancelled,
    /// 会话上下文被压缩为新的追加式摘要。
    ContextCompacted,
    /// Harness 已执行一次错误恢复动作。
    RecoveryAttempted,
    /// 已创建并启动一个子代理会话。
    SubagentStarted,
    /// 子代理会话已结束（成功、失败或取消）。
    SubagentCompleted,
    /// 会话待办清单已整体更新。
    TodoUpdated,
    /// 模型通过 `ask_user_question` 请求用户回答问题。
    QuestionRequested,
    /// 用户已回答或问题组已过期/取消。
    QuestionResolved,
    /// 会话目标已创建、替换或更新（含状态与用量变更）。
    GoalUpdated,
    /// 会话目标已被清除。
    GoalCleared,
    /// 用户消息已持久化入队（尚未成为模型可见消息）。
    InboxEnqueued,
    /// 用户消息已更新（编辑、steer 或重排）。
    InboxUpdated,
    /// 用户消息已从 Inbox 投递为会话消息。
    InboxDelivered,
    /// 用户消息已从 Inbox 取消。
    InboxCancelled,
    /// Inbox 自动推进已暂停。
    InboxPaused,
    /// Inbox 已显式恢复自动推进。
    InboxResumed,
    /// 会话检查点已创建。
    CheckpointCreated,
    /// 会话已恢复到指定检查点。
    CheckpointRestored,
    /// 会话检查点已删除。
    CheckpointDeleted,
    /// 会话归档状态已变更。
    SessionArchived,
    /// 会话已软删除（审计事件保留）。
    SessionDeleted,
}

/// 会话事件流中的只追加事件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Event {
    /// 会话内从 1 开始严格递增的序号。
    pub seq: u64,
    /// 事件所属会话。
    pub session_id: String,
    /// 客户端用于类型化投影的事件类型。
    pub kind: EventKind,
    /// 事件类型相关的 JSON 载荷。
    pub payload: Value,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 读取游标后会话事件的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListEventsParams {
    /// 请求的事件流所属会话。
    pub session_id: String,
    /// 只返回 `seq` 严格大于该值的事件。
    #[serde(default)]
    pub after_seq: u64,
    /// 可选分页大小，Core 会应用自身上限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// 一页会话事件及下次读取游标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListEventsResult {
    /// 按序号升序排列的事件。
    pub events: Vec<Event>,
    /// 下次请求应传入的 `after_seq`。
    pub next_after_seq: u64,
    /// 为 true 时客户端必须重新拉取完整快照，而非继续增量回放。
    pub requires_snapshot: bool,
}

/// `event.subscribe` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventSubscribeParams {
    /// 订阅的事件流所属会话。
    pub session_id: String,
    /// 从该游标之后开始推送；`0` 表示从头开始。
    #[serde(default)]
    pub after_seq: u64,
}

/// `event.subscribe` 成功响应；后续事件通过 JSON-RPC 通知推送。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventSubscribeResult {
    /// 是否已建立订阅。
    pub subscribed: bool,
    /// 当前游标；与请求的 `after_seq` 一致。
    pub after_seq: u64,
}

/// 实时事件通知载荷。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventNotification {
    /// 按序号推进的会话事件。
    pub event: Event,
}

/// 慢消费者或游标失效时发送的重同步通知载荷。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventDesyncNotice {
    /// 发生失步的会话。
    pub session_id: String,
    /// 订阅中断前最后推进到的序号。
    pub after_seq: u64,
    /// 恒为 `true`，提示客户端重新拉取快照或游标。
    pub requires_snapshot: bool,
}

/// 瞬时流式事件：只实时推送、不写入 SQLite。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TransientEvent {
    /// 模型文本增量。
    ModelTextDelta {
        /// 新增文本片段。
        delta: String,
    },
    /// 模型 reasoning 增量。
    ModelReasoningDelta {
        /// reasoning 块序号。
        index: usize,
        /// 新增思考片段。
        delta: String,
    },
    /// 工具调用参数增量。
    ToolCallDelta {
        /// 工具调用序号。
        index: usize,
        /// Provider 工具调用标识。
        call_id: String,
        /// 新增参数 JSON 片段。
        delta: String,
    },
    /// 当前模型尝试被丢弃（重试/阻断/错误），客户端应清空已累积的流式文本。
    StreamReset {
        /// 稳定的丢弃原因标识（例如 `request_finish_retry`）。
        reason: String,
    },
}

/// `event.delta` 实时通知载荷。
///
/// `seq` 为 turn 内瞬时事件序号，仅用于排序与去重，不参与持久事件游标；
/// 客户端断线重连后必须依赖持久事件与快照重新同步。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransientEventNotification {
    /// 会话标识。
    pub session_id: String,
    /// 所属 run。
    pub run_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// turn 内从 1 开始严格递增的瞬时事件序号。
    pub seq: u64,
    /// 瞬时事件载荷。
    pub event: TransientEvent,
}
