//! v1 运行时基础表：compactions、provider_configs、settings。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    execute_ddl, i64_required, string_optional, string_pk, string_required, text_optional,
    text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, compactions_table()).await?;
    execute_ddl(tx, provider_configs_table()).await?;
    execute_ddl(tx, settings_table()).await
}

fn compactions_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::compaction::Entity).if_not_exists();
    for column in [
        string_pk(entities::compaction::Column::Id),
        string_required(entities::compaction::Column::SessionId),
        text_required(entities::compaction::Column::Summary),
        string_optional(entities::compaction::Column::FirstKeptMessageId),
        i64_required(entities::compaction::Column::TokensBefore),
        text_optional(entities::compaction::Column::SystemSnapshotJson),
        i64_required(entities::compaction::Column::CreatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::compaction::Entity,
                entities::compaction::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn provider_configs_table() -> sea_orm::sea_query::TableCreateStatement {
    Table::create()
        .table(entities::provider_config::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::provider_config::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::Provider)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::Protocol)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::BaseUrl)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::CredentialRef)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::ConfigJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned()
}

fn settings_table() -> sea_orm::sea_query::TableCreateStatement {
    Table::create()
        .table(entities::setting::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::setting::Column::Key)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::setting::Column::ValueJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::setting::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned()
}
