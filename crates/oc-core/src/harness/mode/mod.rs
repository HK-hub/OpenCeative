//! 会话工作模式：能力包注册表、提示词模板与工具白名单。

mod builtin;
mod registry;
mod types;

pub use builtin::builtin_modes;
pub use registry::ModeRegistry;
pub use types::ModeCapability;
