//! 基线账单表：model_calls 及其查询索引。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_optional, string_pk, string_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table.table(entities::model_call::Entity).if_not_exists();
    for column in [
        string_pk(entities::model_call::Column::Id),
        string_required(entities::model_call::Column::ProjectId),
        string_required(entities::model_call::Column::SessionId),
        string_optional(entities::model_call::Column::RunId),
        string_optional(entities::model_call::Column::TurnId),
        string_required(entities::model_call::Column::Kind),
        string_required(entities::model_call::Column::Provider),
        string_required(entities::model_call::Column::Model),
        i64_required(entities::model_call::Column::InputTokens),
        i64_required(entities::model_call::Column::OutputTokens),
        i64_required(entities::model_call::Column::CacheReadTokens),
        i64_required(entities::model_call::Column::CacheWriteTokens),
        i64_required(entities::model_call::Column::InputCostMicros),
        i64_required(entities::model_call::Column::OutputCostMicros),
        i64_required(entities::model_call::Column::TotalCostMicros),
        string_required(entities::model_call::Column::CostSource),
        i64_required(entities::model_call::Column::LatencyMs),
        i64_required(entities::model_call::Column::CreatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::model_call::Entity,
                entities::model_call::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_model_calls_session_time")
            .table(entities::model_call::Entity)
            .col(entities::model_call::Column::SessionId)
            .col(entities::model_call::Column::CreatedAtMs)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_model_calls_project_time")
            .table(entities::model_call::Entity)
            .col(entities::model_call::Column::ProjectId)
            .col(entities::model_call::Column::CreatedAtMs)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_model_calls_created_at")
            .table(entities::model_call::Entity)
            .col(entities::model_call::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}
