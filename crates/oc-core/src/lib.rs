//! OpenCreative 本地 Core 运行时。
//!
//! 本 crate 是组合根，负责 SQLite 单写者存储、会话与 controller 租约、
//! 事件游标、协议 RPC 分发以及本地 IPC 传输。核心业务不依赖任何客户端
//! 或 UI 类型；客户端只能通过 `oc-protocol` 与本 crate 交互。

#![forbid(unsafe_code)]

mod config;
pub mod config_system;
mod constants;
pub mod domain;
pub mod harness;
mod infrastructure;
mod ipc;
mod rpc;
mod runtime_config;
#[cfg(test)]
mod testing;

pub use config::{CoreConfig, CoreConfigError};
pub use config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigResolver,
    ConfigScopeType, ConfigService, ConfigValidator, ConfigValue, ConfigValueType, ConfigWrite,
    DefaultConfigValidator, EffectiveScope, KEY_EXECUTION_ENVIRONMENT,
    KEY_EXECUTION_SANDBOX_BACKEND, ResolvedConfig, clamp_history_limit, parse_user_config_value,
};
pub use constants::{
    DEFAULT_EVENT_PAGE_LIMIT, MAX_EVENT_PAGE_LIMIT, OS_SANDBOX_AVAILABLE, SUPPORTED_CAPABILITIES,
};
pub use domain::error::StoreError;
pub use domain::models::{OutboxEvent, RunSnapshot, SpillRef};
pub use domain::repositories::Repositories;
pub use infrastructure::persistence::SqliteDatabase;
pub use infrastructure::persistence::eval::InMemoryEvalStoreFactory;
pub use ipc::{IpcError, serve};
pub use rpc::acp::{AcpError, prompt_to_input, run_acp_stdio};
pub use rpc::{ConnectionState, CoreInitError, CoreService};
pub use runtime_config::{
    ReloadFuture, RestartRequirements, RuntimeConfig, RuntimeConfigError, SettingsReloadReport,
    SettingsReloadStatus, SettingsReloader,
};
