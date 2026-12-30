//! 会话目标表实体（单会话单目标）。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "session_goals")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub session_id: String,
    pub goal_id: String,
    pub objective: String,
    pub status: String,
    pub turn_count: i32,
    pub max_turns: i32,
    pub token_budget: Option<i64>,
    pub tokens_used: i64,
    pub request_budget: Option<i64>,
    pub requests_used: i64,
    pub active_time_budget_ms: Option<i64>,
    pub active_time_ms: i64,
    pub no_progress_turns: i32,
    pub revision: i64,
    pub last_reason: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
