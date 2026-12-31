//! 领域层：值对象与仓储接口。
//!
//! 领域层不依赖 SeaORM、SQLite 或具体文件系统实现；应用层只通过
//! [`repositories`] 中的接口访问持久化能力，具体适配器位于
//! `infrastructure::persistence`。

pub mod error;
pub mod models;
pub mod projection;
pub mod repositories;
pub mod session_log;
