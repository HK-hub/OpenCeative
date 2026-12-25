//! 运行快照表实体。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "run_snapshots")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub run_id: String,
    pub version: i64,
    pub session_id: String,
    pub turn_id: String,
    pub phase: String,
    pub model_calls: i64,
    pub tool_calls: i64,
    pub total_tokens: i64,
    pub output_tokens: i64,
    pub cost_micros: i64,
    pub pending_tool_calls_json: String,
    pub completed: bool,
    pub failure_reason: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
