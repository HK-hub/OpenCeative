//! 基线会话 runner 表：持久 wake doorbell。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    execute_ddl, i64_required, string_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let table = Table::create()
        .table(entities::session_wakeup::Entity)
        .if_not_exists()
        .col(string_required(entities::session_wakeup::Column::SessionId))
        .col(string_required(entities::session_wakeup::Column::Source))
        .col(i64_required(entities::session_wakeup::Column::CreatedAtMs))
        .primary_key(
            Index::create()
                .col(entities::session_wakeup::Column::SessionId)
                .col(entities::session_wakeup::Column::Source),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::session_wakeup::Entity,
                    entities::session_wakeup::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, table).await
}
