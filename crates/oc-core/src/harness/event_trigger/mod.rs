//! 事件触发任务（Event Triggers）：监听 Hook 事件，按会话持久化规则注入提示词并唤醒会话。
//!
//! 与 Cron 共用 `SessionRunner` 唤醒与 `WakeSource` 语义：命中规则的触发经冷却 CAS
//! 后追加一条带 `<event-trigger>` 标记的用户消息，写入持久 doorbell 并请求会话运行。

mod listener;
mod ports;
mod service;
mod types;

pub use listener::EventTriggerListener;
pub use ports::{EventTriggerFuture, EventTriggerService};
pub use service::DefaultEventTriggerService;
pub use types::{
    DEFAULT_EVENT_TRIGGER_COOLDOWN_MS, EventTrigger, EventTriggerCreateRequest, EventTriggerError,
    MAX_EVENT_TRIGGER_COOLDOWN_MS, MAX_EVENT_TRIGGER_NAME_CHARS, MAX_EVENT_TRIGGER_PROMPT_CHARS,
    MAX_EVENT_TRIGGERS_PER_SESSION,
};
