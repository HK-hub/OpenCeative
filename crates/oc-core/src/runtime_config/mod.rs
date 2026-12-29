//! 运行时配置解析：把数据库配置中心有效值转换为 Harness 与 Provider 配置。
//!
//! CLI/GUI/SDK 在启动 Core 时调用 [`RuntimeConfig::resolve`]；解析失败显式
//! 报错，不静默回退到代码硬编码默认（默认值来自 `config_definitions`）。

mod provider_resilience;
pub(crate) mod readers;
pub(crate) mod reload;
mod resolver;
mod types;

pub use reload::{
    ReloadFuture, RestartRequirements, SettingsReloadReport, SettingsReloadStatus, SettingsReloader,
};
pub use types::{RuntimeConfig, RuntimeConfigError};
