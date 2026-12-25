//! SQLite 配置中心仓储：定义、作用域值、历史与 Outbox 的原子写入。

mod common;
mod definitions;
mod delete;
mod history;
mod repository;
mod set;
mod values;

pub use repository::SqliteConfigRepository;
