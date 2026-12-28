//! 基线 Agent Teams 表：teams、team_members、team_messages、team_requests 及索引。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_optional, i64_required, string_pk, string_required,
    text_optional, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, teams_table()).await?;
    execute_ddl(tx, members_table()).await?;
    execute_ddl(tx, messages_table()).await?;
    execute_ddl(tx, requests_table()).await?;
    create_member_indexes(tx).await?;
    create_message_indexes(tx).await?;
    create_request_indexes(tx).await
}

fn teams_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::team::Entity).if_not_exists();
    for column in [
        string_pk(entities::team::Column::LeadSessionId),
        string_required(entities::team::Column::ProjectId),
        string_required(entities::team::Column::Name),
        i64_required(entities::team::Column::CreatedAtMs),
        i64_required(entities::team::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team::Entity,
                entities::team::Column::LeadSessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table.foreign_key(
        ForeignKey::create()
            .from(entities::team::Entity, entities::team::Column::ProjectId)
            .to(entities::project::Entity, entities::project::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn members_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::team_member::Entity).if_not_exists();
    for column in [
        string_pk(entities::team_member::Column::SessionId),
        string_required(entities::team_member::Column::TeamId),
        string_required(entities::team_member::Column::Name),
        string_required(entities::team_member::Column::Role),
        string_required(entities::team_member::Column::Status),
        i64_required(entities::team_member::Column::CreatedAtMs),
        i64_required(entities::team_member::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_member::Entity,
                entities::team_member::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_member::Entity,
                entities::team_member::Column::TeamId,
            )
            .to(
                entities::team::Entity,
                entities::team::Column::LeadSessionId,
            )
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn messages_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::team_message::Entity).if_not_exists();
    for column in [
        string_pk(entities::team_message::Column::Id),
        string_required(entities::team_message::Column::TeamId),
        string_required(entities::team_message::Column::SenderSessionId),
        string_required(entities::team_message::Column::SenderName),
        string_required(entities::team_message::Column::RecipientSessionId),
        string_required(entities::team_message::Column::RecipientName),
        string_required(entities::team_message::Column::Kind),
        ColumnDef::new(entities::team_message::Column::Priority)
            .integer()
            .not_null()
            .to_owned(),
        text_required(entities::team_message::Column::Content),
        i64_required(entities::team_message::Column::CreatedAtMs),
        i64_optional(entities::team_message::Column::DeliveredAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_message::Entity,
                entities::team_message::Column::TeamId,
            )
            .to(
                entities::team::Entity,
                entities::team::Column::LeadSessionId,
            )
            .on_delete(ForeignKeyAction::Cascade),
    );
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_message::Entity,
                entities::team_message::Column::SenderSessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_message::Entity,
                entities::team_message::Column::RecipientSessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn requests_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::team_request::Entity).if_not_exists();
    for column in [
        string_pk(entities::team_request::Column::Id),
        string_required(entities::team_request::Column::TeamId),
        string_required(entities::team_request::Column::Kind),
        string_required(entities::team_request::Column::RequesterSessionId),
        string_required(entities::team_request::Column::RequesterName),
        string_required(entities::team_request::Column::TargetSessionId),
        string_required(entities::team_request::Column::TargetName),
        string_required(entities::team_request::Column::Status),
        text_required(entities::team_request::Column::Payload),
        text_optional(entities::team_request::Column::Resolution),
        i64_required(entities::team_request::Column::CreatedAtMs),
        i64_optional(entities::team_request::Column::ExpiresAtMs),
        i64_optional(entities::team_request::Column::ResolvedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_request::Entity,
                entities::team_request::Column::TeamId,
            )
            .to(
                entities::team::Entity,
                entities::team::Column::LeadSessionId,
            )
            .on_delete(ForeignKeyAction::Cascade),
    );
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_request::Entity,
                entities::team_request::Column::RequesterSessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::team_request::Entity,
                entities::team_request::Column::TargetSessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

async fn create_member_indexes(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .unique()
            .name("uq_team_members_team_name")
            .table(entities::team_member::Entity)
            .col(entities::team_member::Column::TeamId)
            .col(entities::team_member::Column::Name)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_team_members_team_created")
            .table(entities::team_member::Entity)
            .col(entities::team_member::Column::TeamId)
            .col(entities::team_member::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}

async fn create_message_indexes(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_team_messages_recipient_pending")
            .table(entities::team_message::Entity)
            .col(entities::team_message::Column::RecipientSessionId)
            .col(entities::team_message::Column::DeliveredAtMs)
            .col(entities::team_message::Column::Priority)
            .col(entities::team_message::Column::CreatedAtMs)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_team_messages_team_created")
            .table(entities::team_message::Entity)
            .col(entities::team_message::Column::TeamId)
            .col(entities::team_message::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}

async fn create_request_indexes(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_team_requests_team_status")
            .table(entities::team_request::Entity)
            .col(entities::team_request::Column::TeamId)
            .col(entities::team_request::Column::Kind)
            .col(entities::team_request::Column::Status)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_team_requests_team_created")
            .table(entities::team_request::Entity)
            .col(entities::team_request::Column::TeamId)
            .col(entities::team_request::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}
