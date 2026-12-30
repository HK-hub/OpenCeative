//! 持久化消息队列（Inbox）：排队、steer、编辑、排序、立即发送与崩溃恢复。

mod dispatcher;
mod error;
mod ports;
mod service;
mod settings;

pub use dispatcher::DefaultInboxDispatcher;
pub use error::InboxError;
pub use ports::{InboxFuture, InboxService, SessionInboxDispatcher};
pub(crate) use service::support::pause_inbox_if_needed;
pub use service::{DefaultInboxService, InboxServiceDeps};

pub use settings::{
    DEFAULT_INBOX_MAX_ATTACHMENTS, DEFAULT_INBOX_MAX_CONTENT_CHARS,
    DEFAULT_INBOX_MAX_PENDING_ITEMS, DEFAULT_INBOX_MAX_TERMINAL_ITEMS, InboxSettings,
    InboxSettingsError, MAX_INBOX_MAX_ATTACHMENTS, MAX_INBOX_MAX_CONTENT_CHARS,
    MAX_INBOX_MAX_PENDING_ITEMS, MAX_INBOX_MAX_TERMINAL_ITEMS,
};
