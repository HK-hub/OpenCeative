//! 基线会话待办表：每条待办按会话与位置排序。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_optional, string_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let table = Table::create()
        .table(entities::session_todo::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::session_todo::Column::SessionId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::session_todo::Column::Position)
                .integer()
                .not_null(),
        )
        .col(string_required(entities::session_todo::Column::Content))
        .col(string_required(entities::session_todo::Column::Status))
        .col(string_optional(entities::session_todo::Column::ActiveForm))
        .col(i64_required(entities::session_todo::Column::UpdatedAtMs))
        .primary_key(
            Index::create()
                .col(entities::session_todo::Column::SessionId)
                .col(entities::session_todo::Column::Position),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::session_todo::Entity,
                    entities::session_todo::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_session_todos_session_position")
            .table(entities::session_todo::Entity)
            .col(entities::session_todo::Column::SessionId)
            .col(entities::session_todo::Column::Position)
            .to_owned(),
    )
    .await
}
