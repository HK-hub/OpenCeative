//! Outbox 事件表实体。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "outbox_events")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub topic: String,
    pub payload_json: String,
    pub created_at_ms: i64,
    pub attempts: i32,
    pub available_at_ms: i64,
    pub last_error: Option<String>,
    pub dispatched_at_ms: Option<i64>,
    pub dead_at_ms: Option<i64>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
