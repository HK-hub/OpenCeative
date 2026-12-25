//! v4 迁移：运行快照、Outbox、Spill、审批绑定列与新增配置种子。

use sea_orm::sea_query::{ColumnDef, Index, Table};
use sea_orm::{ConnectionTrait, DatabaseTransaction};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_pk, string_required, text_optional,
};
use crate::infrastructure::persistence::migrations::seeds::{seed_configs, v4_seeds};

pub(super) async fn migrate(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_run_snapshots_table(tx).await?;
    create_outbox_table(tx).await?;
    create_spills_table(tx).await?;
    add_approval_columns(tx).await?;
    seed_configs(tx, v4_seeds()).await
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
    let table = Table::create()
        .table(entities::outbox_event::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::outbox_event::Column::Id)
                .big_integer()
                .not_null()
                .auto_increment()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::Topic)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::PayloadJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::DispatchedAtMs)
                .big_integer()
                .null(),
        )
        .to_owned();
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_outbox_events_pending")
            .table(entities::outbox_event::Entity)
            .col(entities::outbox_event::Column::DispatchedAtMs)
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

async fn add_approval_columns(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let columns = [
        ColumnDef::new(entities::approval::Column::RunId)
            .string()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::TurnId)
            .string()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::ToolName)
            .string()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::CallIndex)
            .big_integer()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::ArgumentsDigest)
            .string()
            .null()
            .to_owned(),
    ];
    for column in columns {
        let alter = Table::alter()
            .table(entities::approval::Entity)
            .add_column(column)
            .to_owned();
        tx.execute(&alter).await?;
    }
    Ok(())
}
