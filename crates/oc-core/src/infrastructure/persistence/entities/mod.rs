//! SeaORM 实体定义：与 SQLite 表一一对应。
//!
//! 实体只描述存储结构，不直接暴露给应用层；所有转换由 `mappers` 完成。

pub mod approval;
pub mod compaction;
pub mod config_definition;
pub mod config_history;
pub mod config_value;
pub mod event;
pub mod message;
pub mod outbox_event;
pub mod project;
pub mod provider_config;
pub mod run_snapshot;
pub mod schema_migration;
pub mod session;
pub mod setting;
pub mod spill;
pub mod tool_call;
pub mod worktree;
