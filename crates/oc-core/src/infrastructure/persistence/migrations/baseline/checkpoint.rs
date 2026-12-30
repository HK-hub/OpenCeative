//! 基线检查点表：检查点、恢复操作日志与活动时间线头指针。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    boolean_required, create_index, execute_ddl, i64_required, string_optional, string_pk,
    string_required, text_optional, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, checkpoints_table()).await?;
    execute_ddl(tx, restores_table()).await?;
    execute_ddl(tx, timelines_table()).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_session_checkpoints_session_ordinal_unique")
            .table(entities::session_checkpoint::Entity)
            .col(entities::session_checkpoint::Column::SessionId)
            .col(entities::session_checkpoint::Column::Ordinal)
            .unique()
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_session_checkpoints_session_created")
            .table(entities::session_checkpoint::Entity)
            .col(entities::session_checkpoint::Column::SessionId)
            .col(entities::session_checkpoint::Column::CreatedAtMs)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_checkpoint_restores_session_status")
            .table(entities::session_checkpoint_restore::Entity)
            .col(entities::session_checkpoint_restore::Column::SessionId)
            .col(entities::session_checkpoint_restore::Column::Status)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_checkpoint_restores_session_created")
            .table(entities::session_checkpoint_restore::Entity)
            .col(entities::session_checkpoint_restore::Column::SessionId)
            .col(entities::session_checkpoint_restore::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}

fn checkpoints_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table
        .table(entities::session_checkpoint::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::session_checkpoint::Column::Id),
        string_required(entities::session_checkpoint::Column::SessionId),
        i64_required(entities::session_checkpoint::Column::Ordinal),
        string_required(entities::session_checkpoint::Column::Kind),
        text_optional(entities::session_checkpoint::Column::Label),
        string_optional(entities::session_checkpoint::Column::RunId),
        string_optional(entities::session_checkpoint::Column::TurnId),
        string_optional(entities::session_checkpoint::Column::AnchorMessageId),
        string_optional(entities::session_checkpoint::Column::WorkspaceBackend),
        string_optional(entities::session_checkpoint::Column::WorkspaceRef),
        string_required(entities::session_checkpoint::Column::WorkspaceStatus),
        i64_required(entities::session_checkpoint::Column::FileCount),
        i64_required(entities::session_checkpoint::Column::TotalBytes),
        text_required(entities::session_checkpoint::Column::TodosJson),
        string_optional(entities::session_checkpoint::Column::OriginCheckpointId),
        i64_required(entities::session_checkpoint::Column::CreatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::session_checkpoint::Entity,
                entities::session_checkpoint::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn restores_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table
        .table(entities::session_checkpoint_restore::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::session_checkpoint_restore::Column::Id),
        string_required(entities::session_checkpoint_restore::Column::SessionId),
        string_required(entities::session_checkpoint_restore::Column::CheckpointId),
        string_optional(entities::session_checkpoint_restore::Column::SafetyCheckpointId),
        boolean_required(entities::session_checkpoint_restore::Column::RestoreConversation),
        boolean_required(entities::session_checkpoint_restore::Column::RestoreWorkspace),
        boolean_required(entities::session_checkpoint_restore::Column::RestoreTodos),
        string_optional(entities::session_checkpoint_restore::Column::PreviousHeadMessageId),
        string_required(entities::session_checkpoint_restore::Column::Status),
        string_optional(entities::session_checkpoint_restore::Column::ErrorCode),
        i64_required(entities::session_checkpoint_restore::Column::CreatedAtMs),
        i64_required(entities::session_checkpoint_restore::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::session_checkpoint_restore::Entity,
                entities::session_checkpoint_restore::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn timelines_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table
        .table(entities::session_timeline::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::session_timeline::Column::SessionId),
        string_optional(entities::session_timeline::Column::HeadMessageId),
        i64_required(entities::session_timeline::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::session_timeline::Entity,
                entities::session_timeline::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}
