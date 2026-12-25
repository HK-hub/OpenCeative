//! 数据库单一基线迁移：使用 sea-query DDL Builder 与 SeaORM 基线种子。
//!
//! 正式稳定前只维护 `baseline` 基线（内部标记版本恒为 1），每次变更可直接修改
//! 基线并允许破坏性更新，不保留历史 v2+ 升级迁移；稳定后再引入版本化升级链。

mod baseline;
mod common;
mod runner;
mod seeds;

pub(crate) use runner::run_migrations;
