//! 团队协议请求表实体（shutdown/plan approval 状态与解析）。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "team_requests")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub team_id: String,
    pub kind: String,
    pub requester_session_id: String,
    pub requester_name: String,
    pub target_session_id: String,
    pub target_name: String,
    pub status: String,
    pub payload: String,
    pub resolution: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub resolved_at_ms: Option<i64>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
