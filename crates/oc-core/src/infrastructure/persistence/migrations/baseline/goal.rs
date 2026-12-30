//! 基线会话目标表：每个会话最多一行目标记录。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    execute_ddl, i64_optional, i64_required, string_pk, string_required, text_optional,
    text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let table = Table::create()
        .table(entities::session_goal::Entity)
        .if_not_exists()
        .col(string_pk(entities::session_goal::Column::SessionId))
        .col(string_required(entities::session_goal::Column::GoalId))
        .col(text_required(entities::session_goal::Column::Objective))
        .col(string_required(entities::session_goal::Column::Status))
        .col(
            ColumnDef::new(entities::session_goal::Column::TurnCount)
                .integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::session_goal::Column::MaxTurns)
                .integer()
                .not_null(),
        )
        .col(i64_optional(entities::session_goal::Column::TokenBudget))
        .col(i64_required(entities::session_goal::Column::TokensUsed))
        .col(i64_optional(entities::session_goal::Column::RequestBudget))
        .col(i64_required(entities::session_goal::Column::RequestsUsed))
        .col(i64_optional(
            entities::session_goal::Column::ActiveTimeBudgetMs,
        ))
        .col(i64_required(entities::session_goal::Column::ActiveTimeMs))
        .col(
            ColumnDef::new(entities::session_goal::Column::NoProgressTurns)
                .integer()
                .not_null(),
        )
        .col(i64_required(entities::session_goal::Column::Revision))
        .col(text_optional(entities::session_goal::Column::LastReason))
        .col(i64_required(entities::session_goal::Column::CreatedAtMs))
        .col(i64_required(entities::session_goal::Column::UpdatedAtMs))
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::session_goal::Entity,
                    entities::session_goal::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, table).await
}
