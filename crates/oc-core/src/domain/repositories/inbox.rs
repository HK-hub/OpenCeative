//! 会话持久化消息队列（Inbox）仓储端口。

use oc_protocol::MessageAttachment;

use super::RepoFuture;
use crate::domain::error::StoreError;

/// 消息投递模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxDelivery {
    /// 活动 turn 结束时按顺序投递。
    Queue,
    /// 活动 turn 的安全模型步边界投递。
    Steer,
}

impl InboxDelivery {
    /// 数据库稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Steer => "steer",
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queue" => Some(Self::Queue),
            "steer" => Some(Self::Steer),
            _ => None,
        }
    }
}

/// 队列优先级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxPriority {
    /// 普通优先级。
    Normal,
    /// 立即发送。
    Immediate,
}

impl InboxPriority {
    /// 数据库稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Immediate => "immediate",
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(Self::Normal),
            "immediate" => Some(Self::Immediate),
            _ => None,
        }
    }
}

/// 队列项状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxStatus {
    /// 等待投递。
    Pending,
    /// 已投递。
    Delivered,
    /// 已取消。
    Cancelled,
}

impl InboxStatus {
    /// 数据库稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Delivered => "delivered",
            Self::Cancelled => "cancelled",
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "delivered" => Some(Self::Delivered),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// 队列暂停原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxPauseReason {
    /// 用户显式停止。
    UserStop,
    /// turn 失败后暂停。
    TurnFailed,
    /// 用户手动暂停。
    Manual,
}

impl InboxPauseReason {
    /// 数据库与事件稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserStop => "user_stop",
            Self::TurnFailed => "turn_failed",
            Self::Manual => "manual",
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user_stop" => Some(Self::UserStop),
            "turn_failed" => Some(Self::TurnFailed),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// 一条持久化 Inbox 消息。
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// 待投递顺序。
    pub position: i64,
    /// 用户文本。
    pub content: String,
    /// 附件列表。
    pub attachments: Vec<MessageAttachment>,
    /// 幂等键。
    pub client_request_id: Option<String>,
    /// 入队时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 最近更新时间（UTC Unix 毫秒）。
    pub updated_at_ms: u64,
    /// 投递后的消息标识。
    pub delivered_message_id: Option<String>,
    /// 投递所属 turn。
    pub delivered_turn_id: Option<String>,
    /// 投递时间。
    pub delivered_at_ms: Option<u64>,
    /// 取消时间。
    pub cancelled_at_ms: Option<u64>,
}

/// Inbox 暂停状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxPause {
    /// 暂停原因。
    pub reason: InboxPauseReason,
    /// 暂停时间（UTC Unix 毫秒）。
    pub paused_at_ms: u64,
}

/// 入队输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxEnqueue {
    /// 目标会话。
    pub session_id: String,
    /// 用户文本。
    pub content: String,
    /// 附件列表。
    pub attachments: Vec<MessageAttachment>,
    /// 投递模式。
    pub delivery: InboxDelivery,
    /// 优先级。
    pub priority: InboxPriority,
    /// 幂等键。
    pub client_request_id: Option<String>,
    /// 是否插入到 pending 队首（`send_now` 新消息）。
    pub place_front: bool,
    /// 最大 pending 数；`None` 表示不额外限制。
    pub max_pending: Option<usize>,
    /// 当前时间（UTC Unix 毫秒）。
    pub now_ms: u64,
}

/// 入队结果；`created=false` 表示幂等返回既有项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxEnqueueOutcome {
    /// 新建或既有项。
    pub item: InboxItem,
    /// 是否新建。
    pub created: bool,
}

/// 会话 Inbox 仓储端口。
pub trait SessionInboxRepository: Send + Sync {
    /// 入队并分配序号/位置；幂等键命中时返回既有项。
    fn enqueue(
        &self,
        request: InboxEnqueue,
    ) -> RepoFuture<'_, Result<InboxEnqueueOutcome, StoreError>>;
    /// 列出 pending 项，按 `(position, seq)` 升序。
    fn list_pending(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>>;
    /// 读取单条消息（任意状态）。
    fn get(
        &self,
        session_id: &str,
        item_id: &str,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>>;
    /// 编辑 pending 项文本与附件，不改变顺序/投递模式/优先级。
    fn edit(
        &self,
        session_id: &str,
        item_id: &str,
        content: String,
        attachments: Vec<MessageAttachment>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>>;
    /// 取消 pending 项；非 pending 返回 `None`。
    fn cancel(
        &self,
        session_id: &str,
        item_id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>>;
    /// 切换 pending 项投递模式。
    fn set_delivery(
        &self,
        session_id: &str,
        item_id: &str,
        delivery: InboxDelivery,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>>;
    /// 按完整 pending ID 顺序重排。
    fn reorder(
        &self,
        session_id: &str,
        item_ids: &[String],
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>>;
    /// 将 pending 项设为 Immediate 并移到队首。
    fn send_now_existing(
        &self,
        session_id: &str,
        item_id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>>;
    /// 将 pending 项标记为已投递并记录消息/turn；非 pending 返回 `false`。
    fn mark_delivered(
        &self,
        session_id: &str,
        item_id: &str,
        message_id: &str,
        turn_id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 选取活动 turn 安全边界应投递的普通 Steer 项。
    fn list_boundary_steers(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>>;
    /// 选取空闲边界可启动 turn 的批次。
    fn select_idle_batch(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>>;
    /// pending 数量。
    fn count_pending(&self, session_id: &str) -> RepoFuture<'_, Result<u64, StoreError>>;
    /// 是否存在 Immediate 优先级的 pending 项。
    fn has_immediate_pending(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 列出存在 pending 项的会话。
    fn list_pending_session_ids(&self) -> RepoFuture<'_, Result<Vec<String>, StoreError>>;
    /// 读取暂停状态；无行或未暂停时返回 `None`。
    fn inbox_state(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<InboxPause>, StoreError>>;
    /// 写入暂停状态。
    fn set_paused(
        &self,
        session_id: &str,
        reason: InboxPauseReason,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 清除暂停状态。
    fn clear_paused(&self, session_id: &str, now_ms: u64)
    -> RepoFuture<'_, Result<(), StoreError>>;
    /// 清理超出保留上限的最旧终态行。
    fn prune_terminal(
        &self,
        session_id: &str,
        keep: usize,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
}
