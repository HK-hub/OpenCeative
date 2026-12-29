//! SQLite 持久化适配器：SeaORM 连接、迁移与仓储装配。
//!
//! 应用层只依赖 `domain::repositories` 中的接口；本模块提供基于 SeaORM 的
//! 实现，并通过 [`SqliteDatabase::repositories`] 装配仓储集合。

mod connection;
mod database;
pub mod entities;
mod error;
pub mod eval;
pub mod mappers;
pub mod migrations;
pub mod projections;
pub mod repositories;
mod unit_of_work;

pub use database::SqliteDatabase;
