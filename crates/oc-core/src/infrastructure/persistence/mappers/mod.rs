//! Mapper 层：SeaORM 实体模型与领域/协议值对象之间的双向转换。
//!
//! 所有 JSON 列的序列化、时间戳与枚举字符串转换都集中在这里，
//! Repository 不直接拼接字段，领域层不感知数据库表示。

mod approval;
mod background;
mod checkpoint;
mod common;
mod compaction;
mod config;
mod cron;
mod event;
mod event_trigger;
mod goal;
mod inbox;
mod memory;
mod message;
mod model_call;
mod outbox;
mod project;
mod question;
mod run_snapshot;
mod session;
mod session_log;
mod session_runner;
mod session_summary;
mod task;
mod team;
mod worktree;

pub(crate) use approval::{approval_to_domain, approval_to_model};
pub(crate) use background::{background_task_to_domain, background_task_to_model};
pub(crate) use checkpoint::{
    checkpoint_to_active_model, checkpoint_to_domain, restore_to_active_model, restore_to_domain,
};
pub(crate) use common::{to_i64, to_u64};
pub(crate) use compaction::{compaction_to_domain, compaction_to_model};
pub(crate) use config::{
    config_definition_to_domain, config_history_to_domain, config_value_to_domain,
};
pub(crate) use cron::{
    cron_run_to_domain, cron_run_to_model, cron_schedule_to_domain, cron_schedule_to_model,
};
pub(crate) use event::{event_kind_to_str, event_to_domain};
pub(crate) use event_trigger::{event_trigger_to_domain, event_trigger_to_model};
pub(crate) use goal::{goal_from_model, goal_to_model};
pub(crate) use inbox::{inbox_pause_to_domain, inbox_to_active_model, inbox_to_domain};
pub(crate) use memory::{memory_to_domain, memory_to_model};
pub(crate) use message::{message_role_to_str, message_to_active_model, message_to_domain};
pub(crate) use model_call::{model_call_to_domain, model_call_to_model};
pub(crate) use outbox::outbox_event_to_domain;
pub(crate) use project::project_to_domain;
pub(crate) use question::{question_to_domain, question_to_model};
pub(crate) use run_snapshot::{run_snapshot_to_domain, run_snapshot_to_model};
pub(crate) use session::{decode_additional_dirs, session_to_domain};
pub(crate) use session_log::session_log_to_domain;
pub(crate) use session_runner::{wake_source_to_str, wakeup_to_source};
pub(crate) use session_summary::{session_summary_to_active_model, session_summary_to_record};
pub(crate) use task::{task_to_domain, task_to_model};
pub(crate) use team::{
    team_member_to_domain, team_member_to_model, team_message_to_domain, team_message_to_model,
    team_request_to_domain, team_request_to_model, team_to_domain, team_to_model,
};
pub(crate) use worktree::{worktree_record_to_domain, worktree_record_to_model};
