//! 基线记忆表：memory_entries 及其作用域/去重索引。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_optional, i64_required, string_optional, string_pk,
    string_required, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table.table(entities::memory_entry::Entity).if_not_exists();
    for column in [
        string_pk(entities::memory_entry::Column::Id),
        string_optional(entities::memory_entry::Column::SessionId),
        string_required(entities::memory_entry::Column::Scope),
        string_required(entities::memory_entry::Column::ScopeId),
        string_required(entities::memory_entry::Column::Kind),
        text_required(entities::memory_entry::Column::Content),
        string_required(entities::memory_entry::Column::ContentHash),
        ColumnDef::new(entities::memory_entry::Column::Importance)
            .integer()
            .not_null()
            .to_owned(),
        ColumnDef::new(entities::memory_entry::Column::Pinned)
            .boolean()
            .not_null()
            .to_owned(),
        string_required(entities::memory_entry::Column::Source),
        string_required(entities::memory_entry::Column::Trust),
        i64_required(entities::memory_entry::Column::CreatedAtMs),
        i64_required(entities::memory_entry::Column::UpdatedAtMs),
        i64_optional(entities::memory_entry::Column::LastUsedAtMs),
        ColumnDef::new(entities::memory_entry::Column::UseCount)
            .integer()
            .not_null()
            .to_owned(),
    ] {
        table.col(column);
    }
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_memory_scope")
            .table(entities::memory_entry::Entity)
            .col(entities::memory_entry::Column::Scope)
            .col(entities::memory_entry::Column::ScopeId)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .unique()
            .name("uq_memory_scope_hash")
            .table(entities::memory_entry::Entity)
            .col(entities::memory_entry::Column::Scope)
            .col(entities::memory_entry::Column::ScopeId)
            .col(entities::memory_entry::Column::ContentHash)
            .to_owned(),
    )
    .await
}
