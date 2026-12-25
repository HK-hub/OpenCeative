//! SQLite 持久化适配器：SeaORM 连接、迁移与仓储装配。
//!
//! 应用层只依赖 `domain::repositories` 中的接口；本模块提供基于 SeaORM 的
//! 实现，并通过 `Store` 门面保留旧调用方兼容，门面自身不包含 SQL。

mod database;
pub mod entities;
mod error;
pub mod mappers;
pub mod migrations;
pub mod repositories;
mod store;

pub use database::SqliteDatabase;
pub use store::Store;
