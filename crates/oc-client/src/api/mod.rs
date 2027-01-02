//! `CoreClient` 类型化 RPC 方法（按领域拆分）。

/// 写入配置时的操作者标识。
pub(crate) const CONFIG_ACTOR: &str = "opencreative-tui";
/// 会话作用域类型。
pub(crate) const CONFIG_SCOPE_SESSION: &str = "session";
/// 用户作用域类型。
pub(crate) const CONFIG_SCOPE_USER: &str = "user";

mod catalog;
mod catalog_extra;
mod checkpoint;
mod config;
mod goal;
mod inbox;
mod interaction;
mod panel;
mod session;
mod team;
mod terminal;
mod workspace;
