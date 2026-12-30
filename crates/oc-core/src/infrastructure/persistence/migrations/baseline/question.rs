//! 基线用户问题组表：持久化待回答问题，支持进程重启后恢复对话交互。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_optional, i64_required, string_optional, string_pk,
    string_required, text_optional, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table
        .table(entities::question_request::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::question_request::Column::Id),
        string_required(entities::question_request::Column::SessionId),
        string_required(entities::question_request::Column::RunId),
        string_required(entities::question_request::Column::TurnId),
        string_required(entities::question_request::Column::ToolCallId),
        i64_optional(entities::question_request::Column::ControllerEpoch),
        text_required(entities::question_request::Column::QuestionsJson),
        string_required(entities::question_request::Column::Status),
        text_optional(entities::question_request::Column::AnswersJson),
        string_optional(entities::question_request::Column::Supplement),
        i64_required(entities::question_request::Column::CreatedAtMs),
        i64_optional(entities::question_request::Column::ExpiresAtMs),
        i64_optional(entities::question_request::Column::ResolvedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::question_request::Entity,
                entities::question_request::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_question_requests_session_status")
            .table(entities::question_request::Entity)
            .col(entities::question_request::Column::SessionId)
            .col(entities::question_request::Column::Status)
            .col(entities::question_request::Column::CreatedAtMs)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_question_requests_status_created")
            .table(entities::question_request::Entity)
            .col(entities::question_request::Column::Status)
            .col(entities::question_request::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}
