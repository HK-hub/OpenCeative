//! 审批记录表实体。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "approvals")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub session_id: String,
    pub origin_session_id: Option<String>,
    pub origin_label: Option<String>,
    pub tool_call_id: String,
    pub risk: String,
    pub summary: String,
    pub expires_at_ms: Option<i64>,
    pub decision: Option<String>,
    pub created_at_ms: i64,
    pub run_id: Option<String>,
    pub turn_id: Option<String>,
    pub tool_name: Option<String>,
    pub call_index: Option<i64>,
    pub arguments_digest: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
