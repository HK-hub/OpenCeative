//! 会话检查点恢复操作日志表实体。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "session_checkpoint_restores")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub session_id: String,
    pub checkpoint_id: String,
    pub safety_checkpoint_id: Option<String>,
    pub restore_conversation: bool,
    pub restore_workspace: bool,
    pub restore_todos: bool,
    pub previous_head_message_id: Option<String>,
    pub status: String,
    pub error_code: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
