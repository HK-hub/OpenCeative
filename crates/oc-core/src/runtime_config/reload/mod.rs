//! 配置热加载：Outbox `config.changed` 驱动重解析、校验与原子发布。
//!
//! - `types`：重载报告、状态与需重启项；
//! - `ports`：`SettingsReloader` 端口；
//! - `classify`：热重载/重启边界纯分类算法；
//! - `service`：默认重载器；
//! - `handler`：Outbox 处理器适配器。

mod classify;
mod handler;
mod ports;
mod service;
mod types;

pub(crate) use handler::ConfigReloadHandler;
pub use ports::{ReloadFuture, SettingsReloader};
pub(crate) use service::ReloaderDeps;
pub use service::RuntimeSettingsReloader;
pub use types::{RestartRequirements, SettingsReloadReport, SettingsReloadStatus};
