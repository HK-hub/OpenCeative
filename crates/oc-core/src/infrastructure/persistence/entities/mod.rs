//! SeaORM 实体定义：与 SQLite 表一一对应。
//!
//! 实体只描述存储结构，不直接暴露给应用层；所有转换由 `mappers` 完成。

pub mod approval;
pub mod background_task;
pub mod compaction;
pub mod config_definition;
pub mod config_history;
pub mod config_value;
pub mod cron_run;
pub mod cron_schedule;
pub mod event;
pub mod event_trigger;
pub mod memory_entry;
pub mod message;
pub mod model_call;
pub mod outbox_event;
pub mod project;
pub mod question_request;
pub mod run_snapshot;
pub mod runtime_lease;
pub mod schema_migration;
pub mod session;
pub mod session_checkpoint;
pub mod session_checkpoint_restore;
pub mod session_goal;
pub mod session_inbox;
pub mod session_inbox_state;
pub mod session_log;
pub mod session_summary;
pub mod session_timeline;
pub mod session_todo;
pub mod session_wakeup;
pub mod spill;
pub mod task;
pub mod team;
pub mod team_member;
pub mod team_message;
pub mod team_request;
pub mod tool_call;
pub mod worktree;
pub mod worktree_record;
