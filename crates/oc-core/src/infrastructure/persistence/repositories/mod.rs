//! Repository 实现：使用 SeaORM Entity/Query Builder 访问 SQLite。
//!
//! 每个实现只负责一个聚合或一个明确的数据边界，不包含业务规则；
//! 事务边界、版本 CAS 与 Outbox 原子写入在此层保证。

mod approval;
mod background;
mod checkpoint;
mod compaction;
mod config;
mod constants;
mod controller;
mod cron;
mod event;
mod event_trigger;
mod goal;
mod helpers;
mod lease;
mod memory;
mod message;
mod message_chain;
mod model_call;
mod outbox;
mod project;
mod question;
mod run_snapshot;
mod session;
mod session_fork;
mod session_inbox;
mod session_log;
mod session_runner;
pub(crate) mod session_summary;
mod session_todo;
mod spill;
mod task;
mod team;
mod team_request;
mod worktree;

pub use approval::SqliteApprovalRepository;
pub use background::SqliteBackgroundTaskRepository;
pub use checkpoint::SqliteSessionCheckpointRepository;
pub use compaction::SqliteCompactionRepository;
pub use config::SqliteConfigRepository;
pub use controller::SqliteControllerLeaseRepository;
pub use cron::SqliteCronRepository;
pub use event::SqliteEventRepository;
pub use event_trigger::SqliteEventTriggerRepository;
pub use goal::SqliteGoalRepository;
pub use lease::SqliteRuntimeLeaseRepository;
pub use memory::{SqliteMemoryRetriever, SqliteMemoryStore};
pub use message::SqliteMessageRepository;
pub use model_call::SqliteModelCallRepository;
pub use outbox::SqliteOutboxRepository;
pub use project::SqliteProjectRepository;
pub use question::SqliteQuestionRepository;
pub use run_snapshot::SqliteRunSnapshotRepository;
pub use session::SqliteSessionRepository;
pub use session_inbox::SqliteSessionInboxRepository;
pub use session_log::SqliteSessionLogRepository;
pub use session_runner::SqliteSessionRunnerRepository;
pub use session_summary::SqliteSessionSummaryRepository;
pub use session_todo::SqliteSessionTodoRepository;
pub use spill::SqliteSpillRepository;
pub use task::SqliteTaskRepository;
pub use team::SqliteTeamRepository;
pub use team_request::SqliteTeamRequestRepository;
pub use worktree::SqliteWorktreeRepository;
