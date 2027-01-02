//! 会话表实体。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "sessions")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub project_id: String,
    pub mode: String,
    pub agent_profile: Option<String>,
    pub title: String,
    pub cwd: String,
    pub additional_dirs: String,
    pub parent_session_id: Option<String>,
    pub delegation_depth: i64,
    pub controller_client_id: Option<String>,
    pub controller_lease_epoch: i64,
    pub forked_from_session_id: Option<String>,
    pub forked_from_message_id: Option<String>,
    pub forked_at_ms: Option<i64>,
    pub archived: bool,
    pub deleted: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
