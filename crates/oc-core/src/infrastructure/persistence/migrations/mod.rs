//! 数据库迁移：使用 sea-query DDL Builder 与 SeaORM 实体写入种子数据。
//!
//! 迁移只向前追加，版本与旧实现（v1–v3）保持兼容；所有表结构、索引、
//! 外键与种子配置均通过构造器生成，不手写 SQL 字符串。

mod common;
mod runner;
mod seeds;
mod v1;
mod v2;
mod v3;
mod v4;
mod v5;
mod v6;

pub(crate) use runner::run_migrations;
