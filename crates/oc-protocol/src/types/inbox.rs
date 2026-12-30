//! 会话消息队列（Inbox）协议 DTO：排队、steer、编辑、排序、立即发送与恢复。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::agent::MessageAttachment;

/// 消息投递模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InboxDelivery {
    /// 活动 turn 结束后按队列顺序投递。
    #[default]
    Queue,
    /// 在活动 turn 的下一个安全模型步边界投递。
    Steer,
}

impl InboxDelivery {
    /// 稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Steer => "steer",
        }
    }

    /// 从稳定字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queue" => Some(Self::Queue),
            "steer" => Some(Self::Steer),
            _ => None,
        }
    }
}

/// 队列优先级。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InboxPriority {
    /// 普通优先级。
    #[default]
    Normal,
    /// 立即发送；活动 turn 存在时请求取消并优先投递。
    Immediate,
}

impl InboxPriority {
    /// 稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Immediate => "immediate",
        }
    }

    /// 从稳定字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(Self::Normal),
            "immediate" => Some(Self::Immediate),
            _ => None,
        }
    }
}

/// Inbox 消息状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InboxStatus {
    /// 等待投递。
    Pending,
    /// 已投递为会话消息。
    Delivered,
    /// 已取消。
    Cancelled,
}

impl InboxStatus {
    /// 稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Delivered => "delivered",
            Self::Cancelled => "cancelled",
        }
    }

    /// 从稳定字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "delivered" => Some(Self::Delivered),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// 一条持久化 Inbox 消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxItem {
    /// 消息标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 会话内单调入队序号。
    pub seq: u64,
    /// 投递模式。
    pub delivery: InboxDelivery,
    /// 优先级。
    pub priority: InboxPriority,
    /// 当前状态。
    pub status: InboxStatus,
    /// 待投递顺序；越小越靠前。
    pub position: i64,
    /// 用户文本。
    pub content: String,
    /// 附件列表。
    #[serde(default)]
    pub attachments: Vec<MessageAttachment>,
    /// 幂等键。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_request_id: Option<String>,
    /// 入队时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 最近更新时间（UTC Unix 毫秒）。
    pub updated_at_ms: u64,
    /// 投递后的消息标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_message_id: Option<String>,
    /// 投递所属 turn。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_turn_id: Option<String>,
    /// 投递时间（UTC Unix 毫秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_at_ms: Option<u64>,
    /// 取消时间（UTC Unix 毫秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled_at_ms: Option<u64>,
}

/// Inbox 暂停状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxPause {
    /// 暂停原因（`user_stop` / `turn_failed` / `manual`）。
    pub reason: String,
    /// 暂停时间（UTC Unix 毫秒）。
    pub paused_at_ms: u64,
}

/// `session.inbox.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxListParams {
    /// 目标会话。
    pub session_id: String,
}

/// `session.inbox.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxListResult {
    /// 按 `(position, seq)` 升序排列的 pending 消息。
    pub items: Vec<InboxItem>,
    /// 队列暂停状态；未暂停时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<InboxPause>,
}

/// `session.inbox.enqueue` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxEnqueueParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 用户文本。
    pub content: String,
    /// 附件列表。
    #[serde(default)]
    pub attachments: Vec<MessageAttachment>,
    /// 投递模式；省略时使用 `queue`。
    #[serde(default)]
    pub delivery: InboxDelivery,
    /// 幂等键。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_request_id: Option<String>,
}

/// `session.inbox.enqueue` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxEnqueueResult {
    /// 新建或幂等返回的既有消息。
    pub item: InboxItem,
}

/// `session.inbox.edit` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxEditParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 待编辑消息标识。
    pub item_id: String,
    /// 新文本。
    pub content: String,
    /// 新附件列表；省略时保留原附件。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<MessageAttachment>>,
}

/// `session.inbox.edit` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxEditResult {
    /// 更新后的消息。
    pub item: InboxItem,
}

/// `session.inbox.cancel` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxCancelParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 目标消息标识。
    pub item_id: String,
}

/// `session.inbox.cancel` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxCancelResult {
    /// 取消后的消息（含已完成幂等取消的终态消息）。
    pub item: InboxItem,
}

/// `session.inbox.steer` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxSteerParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 目标消息标识。
    pub item_id: String,
}

/// `session.inbox.steer` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxSteerResult {
    /// 更新后的消息。
    pub item: InboxItem,
}

/// `session.inbox.reorder` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxReorderParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 完整 pending 项顺序。
    pub item_ids: Vec<String>,
}

/// `session.inbox.reorder` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxReorderResult {
    /// 重排后的 pending 消息。
    pub items: Vec<InboxItem>,
}

/// `session.inbox.send_now` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxSendNowParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 既有 pending 消息标识；与 `content` 二选一。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// 新消息文本；与 `item_id` 二选一。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// 新消息附件。
    #[serde(default)]
    pub attachments: Vec<MessageAttachment>,
    /// 新消息幂等键。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_request_id: Option<String>,
}

/// `session.inbox.send_now` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxSendNowResult {
    /// 立即发送的消息。
    pub item: InboxItem,
    /// 是否向活动 turn 发送了取消信号。
    pub cancel_requested: bool,
}

/// `session.inbox.resume` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxResumeParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
}

/// `session.inbox.resume` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxResumeResult {
    /// 当前 pending 消息。
    pub items: Vec<InboxItem>,
    /// 清除后的暂停状态；成功时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<InboxPause>,
}
