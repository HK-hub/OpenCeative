//! 基线后台任务表：background_tasks 及会话/状态索引。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    blob_optional, boolean_required, create_index, execute_ddl, i64_optional, i64_required,
    integer_optional, string_pk, string_required, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table
        .table(entities::background_task::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::background_task::Column::Id),
        string_required(entities::background_task::Column::SessionId),
        text_required(entities::background_task::Column::Command),
        string_required(entities::background_task::Column::Status),
        integer_optional(entities::background_task::Column::ExitCode),
        i64_required(entities::background_task::Column::StartedAtMs),
        i64_optional(entities::background_task::Column::FinishedAtMs),
        i64_required(entities::background_task::Column::TotalBytes),
        boolean_required(entities::background_task::Column::OutputTruncated),
        blob_optional(entities::background_task::Column::Output),
        i64_optional(entities::background_task::Column::DeliveredAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::background_task::Entity,
                entities::background_task::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    execute_ddl(tx, table).await?;
    create_indexes(tx).await
}

async fn create_indexes(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_background_tasks_session_started")
            .table(entities::background_task::Entity)
            .col(entities::background_task::Column::SessionId)
            .col(entities::background_task::Column::StartedAtMs)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_background_tasks_status")
            .table(entities::background_task::Entity)
            .col(entities::background_task::Column::Status)
            .to_owned(),
    )
    .await
}
