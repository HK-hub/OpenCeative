//! Outbox 投递子系统：持久事件路由、指数退避重试、死信与配置变更通知。
//!
//! Outbox 行由业务事务（当前为配置中心写入）与业务数据原子提交；本模块在事务外
//! 由 [`run_outbox_worker`] 或手动 [`OutboxDispatcher::dispatch_once`] 投递，语义为
//! at-least-once，处理器必须幂等。失败不会回滚已提交业务数据。

mod config_change;
mod dispatcher;
mod error;
mod ports;
mod settings;
mod types;
mod worker;

pub use config_change::ConfigChangeNotifier;
pub use dispatcher::DefaultOutboxDispatcher;
#[cfg(test)]
pub(crate) use dispatcher::retry_delay_ms;
pub use error::OutboxError;
pub use ports::{OutboxDispatcher, OutboxFuture, OutboxHandler};
pub use settings::{
    DEFAULT_OUTBOX_BATCH_SIZE, DEFAULT_OUTBOX_MAX_ATTEMPTS, DEFAULT_OUTBOX_POLL_INTERVAL_MS,
    DEFAULT_OUTBOX_RETRY_BASE_DELAY_MS, DEFAULT_OUTBOX_RETRY_MAX_DELAY_MS, MAX_OUTBOX_BATCH_SIZE,
    MAX_OUTBOX_MAX_ATTEMPTS, MAX_OUTBOX_POLL_INTERVAL_MS, MAX_OUTBOX_RETRY_BASE_DELAY_MS,
    MAX_OUTBOX_RETRY_MAX_DELAY_MS, MIN_OUTBOX_POLL_INTERVAL_MS, MIN_OUTBOX_RETRY_BASE_DELAY_MS,
    MIN_OUTBOX_RETRY_MAX_DELAY_MS, OutboxSettings,
};
pub use types::{
    MAX_HANDLER_ERROR_CHARS, OUTBOX_TOPIC_CONFIG_CHANGED, OutboxDispatchReport, OutboxHandlerError,
};
pub use worker::run_outbox_worker;
