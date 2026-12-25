//! 第一方编译期插件、阶段、钩子与模式能力包契约。
//!
//! 插件通过显式 trait 注册能力与钩子，构建注册表时统一校验重复项、
//! 缺失依赖与环。本 crate 不依赖 `oc-core`，也不提供动态库 ABI。

#![forbid(unsafe_code)]

mod error;
mod ordering;
mod registry;
mod types;

pub use error::PluginError;
pub use registry::{Plugin, PluginRegistry, PluginRegistryBuilder};
pub use types::{HookSpec, HookStage};
