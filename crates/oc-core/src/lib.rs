//! OpenCreative 本地 Core 运行时。
//!
//! 本 crate 是组合根，负责 SQLite 单写者存储、会话与 controller 租约、
//! 事件游标、协议 RPC 分发以及本地 IPC 传输。核心业务不依赖任何客户端
//! 或 UI 类型；客户端只能通过 `oc-protocol` 与本 crate 交互。

#![forbid(unsafe_code)]

mod config;
mod constants;
mod ipc;
mod rpc;
mod store;

pub use config::{CoreConfig, CoreConfigError};
pub use constants::{
    DEFAULT_EVENT_PAGE_LIMIT, MAX_EVENT_PAGE_LIMIT, OS_SANDBOX_AVAILABLE, SUPPORTED_CAPABILITIES,
};
pub use ipc::{IpcError, serve};
pub use rpc::{ConnectionState, CoreService};
pub use store::{Store, StoreError};
