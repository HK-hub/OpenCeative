//! 基线会话日志表：`session_logs`（append-only 事件溯源会话日志）。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    execute_ddl, i64_required, string_required, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, session_logs_table()).await
}

fn session_logs_table() -> sea_orm::sea_query::TableCreateStatement {
    Table::create()
        .table(entities::session_log::Entity)
        .if_not_exists()
        .col(string_required(entities::session_log::Column::SessionId))
        .col(i64_required(entities::session_log::Column::Seq))
        .col(string_required(entities::session_log::Column::Kind))
        .col(text_required(entities::session_log::Column::PayloadJson))
        .col(i64_required(entities::session_log::Column::CreatedAtMs))
        .primary_key(
            Index::create()
                .col(entities::session_log::Column::SessionId)
                .col(entities::session_log::Column::Seq),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::session_log::Entity,
                    entities::session_log::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}
