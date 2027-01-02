//! 配置中心键名、历史条数上限与共享常量（按领域拆分）。
//!
//! 由 `config_system/mod.rs` 统一 re-export，外部继续使用 `crate::config_system::KEY_*`。

mod agent_runtime;
mod product_features;

pub use agent_runtime::*;
pub use product_features::*;
