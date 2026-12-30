//! 会话检查点表实体。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "session_checkpoints")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub session_id: String,
    pub ordinal: i64,
    pub kind: String,
    pub label: Option<String>,
    pub run_id: Option<String>,
    pub turn_id: Option<String>,
    pub anchor_message_id: Option<String>,
    pub workspace_backend: Option<String>,
    pub workspace_ref: Option<String>,
    pub workspace_status: String,
    pub file_count: i64,
    pub total_bytes: i64,
    pub todos_json: String,
    pub origin_checkpoint_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
