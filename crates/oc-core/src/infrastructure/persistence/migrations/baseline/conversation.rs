//! 基线对话与审批表：events、messages、tool_calls、approvals。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    execute_ddl, i64_optional, i64_required, string_optional, string_pk, string_required,
    text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, events_table()).await?;
    execute_ddl(tx, messages_table()).await?;
    execute_ddl(tx, tool_calls_table()).await?;
    execute_ddl(tx, approvals_table()).await
}

fn events_table() -> sea_orm::sea_query::TableCreateStatement {
    Table::create()
        .table(entities::event::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::event::Column::SessionId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::event::Column::Seq)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::event::Column::Kind)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::event::Column::PayloadJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::event::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .primary_key(
            Index::create()
                .col(entities::event::Column::SessionId)
                .col(entities::event::Column::Seq),
        )
        .foreign_key(
            ForeignKey::create()
                .from(entities::event::Entity, entities::event::Column::SessionId)
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}

fn messages_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::message::Entity).if_not_exists();
    for column in message_columns() {
        table.col(column);
    }
    table
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::message::Entity,
                    entities::message::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}

fn message_columns() -> [ColumnDef; 10] {
    [
        string_pk(entities::message::Column::Id),
        string_required(entities::message::Column::SessionId),
        string_optional(entities::message::Column::ParentId),
        string_required(entities::message::Column::Role),
        text_required(entities::message::Column::ContentJson),
        ColumnDef::new(entities::message::Column::AttachmentsJson)
            .text()
            .not_null()
            .default("[]")
            .to_owned(),
        ColumnDef::new(entities::message::Column::ToolCallsJson)
            .text()
            .not_null()
            .default("[]")
            .to_owned(),
        ColumnDef::new(entities::message::Column::ReasoningJson)
            .text()
            .not_null()
            .default("[]")
            .to_owned(),
        string_optional(entities::message::Column::ToolCallId),
        i64_required(entities::message::Column::CreatedAtMs),
    ]
}

fn tool_calls_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::tool_call::Entity).if_not_exists();
    for column in [
        string_pk(entities::tool_call::Column::Id),
        string_required(entities::tool_call::Column::SessionId),
        string_required(entities::tool_call::Column::RunId),
        string_required(entities::tool_call::Column::Name),
        text_required(entities::tool_call::Column::ArgumentsJson),
        string_required(entities::tool_call::Column::Status),
        string_optional(entities::tool_call::Column::TicketId),
        i64_required(entities::tool_call::Column::CreatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::tool_call::Entity,
                entities::tool_call::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn approvals_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::approval::Entity).if_not_exists();
    for column in [
        string_pk(entities::approval::Column::Id),
        string_required(entities::approval::Column::SessionId),
        string_optional(entities::approval::Column::OriginSessionId),
        string_optional(entities::approval::Column::OriginLabel),
        string_required(entities::approval::Column::ToolCallId),
        string_required(entities::approval::Column::Risk),
        text_required(entities::approval::Column::Summary),
        i64_optional(entities::approval::Column::ExpiresAtMs),
        string_optional(entities::approval::Column::Decision),
        i64_required(entities::approval::Column::CreatedAtMs),
        ColumnDef::new(entities::approval::Column::RunId)
            .string()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::TurnId)
            .string()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::ToolName)
            .string()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::CallIndex)
            .big_integer()
            .null()
            .to_owned(),
        ColumnDef::new(entities::approval::Column::ArgumentsDigest)
            .string()
            .null()
            .to_owned(),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::approval::Entity,
                entities::approval::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}
