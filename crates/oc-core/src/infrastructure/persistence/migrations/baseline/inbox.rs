//! 基线会话 Inbox 表：pending 消息与暂停状态。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_optional, i64_required, string_optional, string_pk,
    string_required, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, inbox_table()).await?;
    execute_ddl(tx, inbox_state_table()).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_session_inbox_session_seq_unique")
            .table(entities::session_inbox::Entity)
            .col(entities::session_inbox::Column::SessionId)
            .col(entities::session_inbox::Column::Seq)
            .unique()
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_session_inbox_client_request_unique")
            .table(entities::session_inbox::Entity)
            .col(entities::session_inbox::Column::SessionId)
            .col(entities::session_inbox::Column::ClientRequestId)
            .unique()
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_session_inbox_session_status_position")
            .table(entities::session_inbox::Entity)
            .col(entities::session_inbox::Column::SessionId)
            .col(entities::session_inbox::Column::Status)
            .col(entities::session_inbox::Column::Position)
            .to_owned(),
    )
    .await
}

fn inbox_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::session_inbox::Entity).if_not_exists();
    for column in [
        string_pk(entities::session_inbox::Column::Id),
        string_required(entities::session_inbox::Column::SessionId),
        i64_required(entities::session_inbox::Column::Seq),
        string_required(entities::session_inbox::Column::Delivery),
        string_required(entities::session_inbox::Column::Priority),
        string_required(entities::session_inbox::Column::Status),
        i64_required(entities::session_inbox::Column::Position),
        text_required(entities::session_inbox::Column::Content),
        text_required(entities::session_inbox::Column::AttachmentsJson),
        string_optional(entities::session_inbox::Column::ClientRequestId),
        i64_required(entities::session_inbox::Column::CreatedAtMs),
        i64_required(entities::session_inbox::Column::UpdatedAtMs),
        string_optional(entities::session_inbox::Column::DeliveredMessageId),
        string_optional(entities::session_inbox::Column::DeliveredTurnId),
        i64_optional(entities::session_inbox::Column::DeliveredAtMs),
        i64_optional(entities::session_inbox::Column::CancelledAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::session_inbox::Entity,
                entities::session_inbox::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn inbox_state_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table
        .table(entities::session_inbox_state::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::session_inbox_state::Column::SessionId),
        string_optional(entities::session_inbox_state::Column::PausedReason),
        i64_optional(entities::session_inbox_state::Column::PausedAtMs),
        i64_required(entities::session_inbox_state::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::session_inbox_state::Entity,
                entities::session_inbox_state::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}
