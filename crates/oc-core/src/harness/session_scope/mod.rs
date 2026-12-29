//! 会话作用域设置解析：按项目/模式/画像/会话叠加配置，输出 turn 快照与工具白名单。

mod config_resolver;
mod overlay;
mod ports;

pub use config_resolver::ConfigScopeResolver;
pub use ports::{PassthroughScopeResolver, ResolvedSessionScope, SessionSettingsResolver};
