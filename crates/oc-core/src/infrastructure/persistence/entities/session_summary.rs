//! 会话摘要投影检查点表实体。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "session_summaries")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub session_id: String,
    pub schema_version: i64,
    pub last_event_seq: i64,
    pub title: String,
    pub cwd: String,
    pub parent_session_id: Option<String>,
    pub controller_client_id: Option<String>,
    pub controller_lease_epoch: i64,
    pub turns_started: i64,
    pub turns_completed: i64,
    pub turns_failed: i64,
    pub turns_cancelled: i64,
    pub assistant_messages: i64,
    pub tool_calls_started: i64,
    pub tool_calls_completed: i64,
    pub tool_calls_failed: i64,
    pub approvals_requested: i64,
    pub approvals_resolved: i64,
    pub compactions: i64,
    pub recovery_attempts: i64,
    pub subagents_started: i64,
    pub subagents_completed: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub last_context_tokens: i64,
    pub input_tokens_total: i64,
    pub output_tokens_total: i64,
    pub cache_read_tokens_total: i64,
    pub cache_write_tokens_total: i64,
    pub last_model: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
