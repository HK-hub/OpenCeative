//! 事件触发任务领域类型与校验。

use thiserror::Error;

use crate::domain::error::StoreError;

/// 事件触发名称最大字符数。
pub const MAX_EVENT_TRIGGER_NAME_CHARS: usize = 120;
/// 事件触发提示词最大字符数。
pub const MAX_EVENT_TRIGGER_PROMPT_CHARS: usize = 32_000;
/// 冷却时间上限（毫秒，24 小时）。
pub const MAX_EVENT_TRIGGER_COOLDOWN_MS: u64 = 86_400_000;
/// 默认冷却时间（毫秒）。
pub const DEFAULT_EVENT_TRIGGER_COOLDOWN_MS: u64 = 60_000;
/// 单会话事件触发数量上限。
pub const MAX_EVENT_TRIGGERS_PER_SESSION: usize = 32;

/// 持久化的事件触发定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventTrigger {
    /// 触发标识。
    pub id: String,
    /// 绑定会话。
    pub session_id: String,
    /// 显示名称。
    pub name: String,
    /// 规范 Hook 事件名（如 `Stop`、`PostToolUseFailure`）。
    pub event_name: String,
    /// 触发时注入的提示词。
    pub prompt: String,
    /// 冷却时间（毫秒）。
    pub cooldown_ms: u64,
    /// 是否启用。
    pub enabled: bool,
    /// 最近一次触发时间（UTC Unix 毫秒）。
    pub last_fired_at_ms: Option<u64>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 更新时间（UTC Unix 毫秒）。
    pub updated_at_ms: u64,
}

/// 创建事件触发的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventTriggerCreateRequest {
    /// 绑定会话。
    pub session_id: String,
    /// 显示名称。
    pub name: Option<String>,
    /// 规范 Hook 事件名。
    pub event_name: String,
    /// 触发时注入的提示词。
    pub prompt: String,
    /// 冷却时间（毫秒）；省略时使用默认 60s。
    pub cooldown_ms: Option<u64>,
    /// 是否启用；省略时 true。
    pub enabled: Option<bool>,
}

/// 事件触发错误。
#[derive(Debug, Error)]
pub enum EventTriggerError {
    /// 请求参数非法。
    #[error("事件触发请求无效：{0}")]
    InvalidRequest(String),
    /// 会话不存在。
    #[error("会话不存在：{0}")]
    SessionNotFound(String),
    /// 触发不存在。
    #[error("事件触发不存在：{0}")]
    NotFound(String),
    /// 达到单会话数量上限。
    #[error("事件触发数量已达上限：{0}")]
    TooManyTriggers(usize),
    /// 存储错误。
    #[error("事件触发存储错误：{0}")]
    Store(#[from] StoreError),
}
