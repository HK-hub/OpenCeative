//! 基线事件触发表：`event_triggers`（Hook 事件名匹配、冷却与注入提示词）。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    boolean_required, create_index, execute_ddl, i64_optional, i64_required, string_pk,
    string_required, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let table = Table::create()
        .table(entities::event_trigger::Entity)
        .if_not_exists()
        .col(string_pk(entities::event_trigger::Column::Id))
        .col(string_required(entities::event_trigger::Column::SessionId))
        .col(string_required(entities::event_trigger::Column::Name))
        .col(string_required(entities::event_trigger::Column::EventName))
        .col(text_required(entities::event_trigger::Column::Prompt))
        .col(i64_required(entities::event_trigger::Column::CooldownMs))
        .col(boolean_required(entities::event_trigger::Column::Enabled))
        .col(i64_optional(entities::event_trigger::Column::LastFiredAtMs))
        .col(i64_required(entities::event_trigger::Column::CreatedAtMs))
        .col(i64_required(entities::event_trigger::Column::UpdatedAtMs))
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::event_trigger::Entity,
                    entities::event_trigger::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .name("idx_event_triggers_session_event")
            .table(entities::event_trigger::Entity)
            .col(entities::event_trigger::Column::SessionId)
            .col(entities::event_trigger::Column::EventName)
            .if_not_exists()
            .to_owned(),
    )
    .await
}
