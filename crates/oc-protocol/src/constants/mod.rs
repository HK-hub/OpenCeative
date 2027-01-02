//! 协议常量：模式 ID、配置键、能力标识、工具名与 JSON-RPC 方法名。
//!
//! 按领域拆分到独立文件避免 `lib.rs` 超限；在 crate 根 re-export 保持
//! `oc_protocol::methods::*` 等既有路径不变。

pub mod capabilities;
pub mod config_keys;
pub mod methods;
pub mod modes;
pub mod tools;
pub mod workspace;
