//! 数据库配置中心 CLI 子命令。
//!
//! `config list/get/set/unset/history` 复用 `oc-core` 的 `ConfigService`，
//! 与未来 GUI `config.*` RPC 共用校验、作用域解析与审计逻辑。
//! 命令输出统一为 JSON，便于脚本与后续客户端复用。

mod args;
mod commands;

pub(crate) use args::ConfigArgs;
pub(crate) use commands::run;
