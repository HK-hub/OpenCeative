//! 会话 Inbox 表实体：持久化排队与 steer 消息。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "session_inbox")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub session_id: String,
    pub seq: i64,
    pub delivery: String,
    pub priority: String,
    pub status: String,
    pub position: i64,
    pub content: String,
    pub attachments_json: String,
    pub client_request_id: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub delivered_message_id: Option<String>,
    pub delivered_turn_id: Option<String>,
    pub delivered_at_ms: Option<i64>,
    pub cancelled_at_ms: Option<i64>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
