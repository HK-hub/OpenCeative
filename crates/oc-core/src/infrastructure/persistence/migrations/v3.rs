//! v3 迁移：配置定义、作用域覆盖值、变更历史表与初始配置种子。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_pk, string_required, text_optional,
    text_required,
};
use crate::infrastructure::persistence::migrations::seeds::{seed_configs, v3_seeds};

pub(super) async fn migrate(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_definitions_table(tx).await?;
    create_values_table(tx).await?;
    create_history_table(tx).await?;
    seed_configs(tx, v3_seeds()).await
}

async fn create_definitions_table(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table
        .table(entities::config_definition::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::config_definition::Column::ConfigKey),
        string_required(entities::config_definition::Column::Category),
        text_required(entities::config_definition::Column::TagsJson),
        string_required(entities::config_definition::Column::ValueType),
        text_required(entities::config_definition::Column::DefaultValueJson),
        text_required(entities::config_definition::Column::Description),
        text_required(entities::config_definition::Column::ConstraintsJson),
        ColumnDef::new(entities::config_definition::Column::IsSecretRef)
            .boolean()
            .not_null()
            .default(false)
            .to_owned(),
        ColumnDef::new(entities::config_definition::Column::IsEditable)
            .boolean()
            .not_null()
            .default(true)
            .to_owned(),
        i64_required(entities::config_definition::Column::CreatedAtMs),
        i64_required(entities::config_definition::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    execute_ddl(tx, table).await
}

async fn create_values_table(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table.table(entities::config_value::Entity).if_not_exists();
    for column in [
        string_pk(entities::config_value::Column::Id),
        string_required(entities::config_value::Column::ConfigKey),
        string_required(entities::config_value::Column::ScopeType),
        ColumnDef::new(entities::config_value::Column::ScopeId)
            .string()
            .not_null()
            .default("")
            .to_owned(),
        text_required(entities::config_value::Column::ValueJson),
        ColumnDef::new(entities::config_value::Column::Version)
            .big_integer()
            .not_null()
            .default(1)
            .to_owned(),
        i64_required(entities::config_value::Column::CreatedAtMs),
        i64_required(entities::config_value::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.index(
        Index::create()
            .name("uq_config_values_scope")
            .col(entities::config_value::Column::ConfigKey)
            .col(entities::config_value::Column::ScopeType)
            .col(entities::config_value::Column::ScopeId)
            .unique(),
    );
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_config_values_scope")
            .table(entities::config_value::Entity)
            .col(entities::config_value::Column::ScopeType)
            .col(entities::config_value::Column::ScopeId)
            .to_owned(),
    )
    .await
}

async fn create_history_table(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table
        .table(entities::config_history::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::config_history::Column::Id),
        string_required(entities::config_history::Column::ConfigKey),
        string_required(entities::config_history::Column::ScopeType),
        ColumnDef::new(entities::config_history::Column::ScopeId)
            .string()
            .not_null()
            .default("")
            .to_owned(),
        text_optional(entities::config_history::Column::OldValueJson),
        text_optional(entities::config_history::Column::NewValueJson),
        string_required(entities::config_history::Column::Actor),
        text_optional(entities::config_history::Column::Reason),
        i64_required(entities::config_history::Column::CreatedAtMs),
    ] {
        table.col(column);
    }
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_config_history_key")
            .table(entities::config_history::Entity)
            .col(entities::config_history::Column::ConfigKey)
            .col(entities::config_history::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}
