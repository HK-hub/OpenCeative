//! OpenCreative 本地 Core 的客户端 SDK：IPC 传输、类型化客户端、事件流、
//! 控制器租约、Core 启动器与共享会话事件投影。
//!
//! 本 crate 只依赖 `oc-protocol`，不理解 SQLite、会话内部状态或 UI。
//! 客户端通过 `CoreClient` 发起类型化 JSON-RPC 请求，通过 `EventStream`
//! 消费持久事件/瞬时增量/desync 通知，通过 `SessionProjection` 将事件折叠为
//! 可供 TUI/未来客户端渲染的共享投影模型。

#![forbid(unsafe_code)]

mod api;
mod client;
mod controller;
mod error;
mod events;
mod launch;
mod projection;
mod transport;

pub use client::{CoreClient, CoreClientOptions, DEFAULT_CLIENT_NAME};
pub use controller::ControllerStatus;
pub use error::ClientError;
pub use events::{ClientEvent, EventStream};
pub use launch::{
    CoreLaunchOptions, DEFAULT_CORE_STARTUP_TIMEOUT_MS, default_database_path, default_endpoint,
};
pub use projection::{
    ActiveTurn, ConnectionPhase, ContextUsage, ProjectionDirty, SessionProjection, StreamingDraft,
    ToolCallDraft, ToolCallStatus, TranscriptItem,
};
pub use transport::LocalClient;
