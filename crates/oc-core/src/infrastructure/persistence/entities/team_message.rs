//! 团队邮箱消息表实体（只追加；`delivered_at_ms` 标记消费时间）。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "team_messages")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub team_id: String,
    pub sender_session_id: String,
    pub sender_name: String,
    pub recipient_session_id: String,
    pub recipient_name: String,
    pub kind: String,
    pub priority: i32,
    pub content: String,
    pub created_at_ms: i64,
    pub delivered_at_ms: Option<i64>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
