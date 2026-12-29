//! 基线运行状态表：run_snapshots、outbox_events、spills。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_pk, string_required, text_optional,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_run_snapshots_table(tx).await?;
    create_outbox_table(tx).await?;
    create_spills_table(tx).await
}

async fn create_run_snapshots_table(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table.table(entities::run_snapshot::Entity).if_not_exists();
    for column in [
        string_pk(entities::run_snapshot::Column::RunId),
        i64_required(entities::run_snapshot::Column::Version),
        string_required(entities::run_snapshot::Column::SessionId),
        string_required(entities::run_snapshot::Column::TurnId),
        string_required(entities::run_snapshot::Column::Phase),
        i64_required(entities::run_snapshot::Column::ModelCalls),
        i64_required(entities::run_snapshot::Column::ToolCalls),
        i64_required(entities::run_snapshot::Column::TotalTokens),
        i64_required(entities::run_snapshot::Column::OutputTokens),
        i64_required(entities::run_snapshot::Column::CostMicros),
        ColumnDef::new(entities::run_snapshot::Column::PendingToolCallsJson)
            .text()
            .not_null()
            .default("[]")
            .to_owned(),
        ColumnDef::new(entities::run_snapshot::Column::Completed)
            .boolean()
            .not_null()
            .default(false)
            .to_owned(),
        text_optional(entities::run_snapshot::Column::FailureReason),
        i64_required(entities::run_snapshot::Column::CreatedAtMs),
        i64_required(entities::run_snapshot::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_run_snapshots_incomplete")
            .table(entities::run_snapshot::Entity)
            .col(entities::run_snapshot::Column::Completed)
            .col(entities::run_snapshot::Column::UpdatedAtMs)
            .to_owned(),
    )
    .await
}

async fn create_outbox_table(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table.table(entities::outbox_event::Entity).if_not_exists();
    for column in outbox_columns() {
        table.col(column);
    }
    execute_ddl(tx, table).await?;
    create_outbox_indexes(tx).await
}

fn outbox_columns() -> Vec<ColumnDef> {
    vec![
        ColumnDef::new(entities::outbox_event::Column::Id)
            .big_integer()
            .not_null()
            .auto_increment()
            .primary_key()
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::Topic)
            .string()
            .not_null()
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::PayloadJson)
            .text()
            .not_null()
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::CreatedAtMs)
            .big_integer()
            .not_null()
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::Attempts)
            .integer()
            .not_null()
            .default(0)
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::AvailableAtMs)
            .big_integer()
            .not_null()
            .default(0)
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::LastError)
            .text()
            .null()
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::DispatchedAtMs)
            .big_integer()
            .null()
            .to_owned(),
        ColumnDef::new(entities::outbox_event::Column::DeadAtMs)
            .big_integer()
            .null()
            .to_owned(),
    ]
}

async fn create_outbox_indexes(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_outbox_events_pending")
            .table(entities::outbox_event::Entity)
            .col(entities::outbox_event::Column::DispatchedAtMs)
            .col(entities::outbox_event::Column::DeadAtMs)
            .col(entities::outbox_event::Column::AvailableAtMs)
            .col(entities::outbox_event::Column::Id)
            .to_owned(),
    )
    .await
}

async fn create_spills_table(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let table = Table::create()
        .table(entities::spill::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::spill::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::SessionId)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::ToolName)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::Content)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned();
    execute_ddl(tx, table).await
}
