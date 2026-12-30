//! 用户问题组持久化表实体：记录待回答、已解决、取消或过期的交互问题。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "question_requests")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub session_id: String,
    pub run_id: String,
    pub turn_id: String,
    pub tool_call_id: String,
    pub controller_epoch: Option<i64>,
    pub questions_json: String,
    pub status: String,
    pub answers_json: Option<String>,
    pub supplement: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub resolved_at_ms: Option<i64>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
