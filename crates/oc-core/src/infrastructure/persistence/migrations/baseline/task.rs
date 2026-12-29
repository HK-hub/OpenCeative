//! 基线任务表：tasks 及会话查询索引。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_pk, string_required, text_optional,
    text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table.table(entities::task::Entity).if_not_exists();
    for column in [
        string_pk(entities::task::Column::Id),
        string_required(entities::task::Column::SessionId),
        string_required(entities::task::Column::Subject),
        text_required(entities::task::Column::Description),
        string_required(entities::task::Column::Status),
        text_optional(entities::task::Column::OwnerSessionId),
        text_optional(entities::task::Column::OwnerName),
        text_optional(entities::task::Column::Worktree),
        text_required(entities::task::Column::BlockedByJson),
        i64_required(entities::task::Column::Revision),
        i64_required(entities::task::Column::CreatedAtMs),
        i64_required(entities::task::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(entities::task::Entity, entities::task::Column::SessionId)
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_tasks_session_created")
            .table(entities::task::Entity)
            .col(entities::task::Column::SessionId)
            .col(entities::task::Column::CreatedAtMs)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_tasks_session_status_created")
            .table(entities::task::Entity)
            .col(entities::task::Column::SessionId)
            .col(entities::task::Column::Status)
            .col(entities::task::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}
