//! 基线运行时基础表：compactions。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    execute_ddl, i64_required, string_optional, string_pk, string_required, text_optional,
    text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, compactions_table()).await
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
        string_optional(entities::compaction::Column::SourceHeadMessageId),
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
