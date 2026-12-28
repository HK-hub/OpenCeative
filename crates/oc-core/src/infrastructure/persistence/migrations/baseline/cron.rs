//! 基线 Cron 表：cron_schedules、cron_runs 及会话/到期/运行历史索引。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_optional, i64_required, string_optional, string_pk,
    string_required, text_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, schedules_table()).await?;
    execute_ddl(tx, runs_table()).await?;
    create_schedule_indexes(tx).await?;
    create_run_index(tx).await
}

fn schedules_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::cron_schedule::Entity).if_not_exists();
    for column in [
        string_pk(entities::cron_schedule::Column::Id),
        string_required(entities::cron_schedule::Column::SessionId),
        string_required(entities::cron_schedule::Column::ProjectId),
        string_required(entities::cron_schedule::Column::Name),
        string_required(entities::cron_schedule::Column::CronExpression),
        string_required(entities::cron_schedule::Column::Timezone),
        text_required(entities::cron_schedule::Column::Prompt),
        ColumnDef::new(entities::cron_schedule::Column::Recurring)
            .boolean()
            .not_null()
            .to_owned(),
        string_required(entities::cron_schedule::Column::Status),
        i64_optional(entities::cron_schedule::Column::NextRunAtMs),
        i64_optional(entities::cron_schedule::Column::ExpiresAtMs),
        i64_optional(entities::cron_schedule::Column::LastRunAtMs),
        string_optional(entities::cron_schedule::Column::LastOutcome),
        string_optional(entities::cron_schedule::Column::LastError),
        ColumnDef::new(entities::cron_schedule::Column::RunCount)
            .big_integer()
            .not_null()
            .default(0)
            .to_owned(),
        i64_required(entities::cron_schedule::Column::CreatedAtMs),
        i64_required(entities::cron_schedule::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::cron_schedule::Entity,
                entities::cron_schedule::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::cron_schedule::Entity,
                entities::cron_schedule::Column::ProjectId,
            )
            .to(entities::project::Entity, entities::project::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

fn runs_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::cron_run::Entity).if_not_exists();
    for column in [
        string_pk(entities::cron_run::Column::Id),
        string_required(entities::cron_run::Column::ScheduleId),
        i64_required(entities::cron_run::Column::ScheduledForMs),
        i64_required(entities::cron_run::Column::StartedAtMs),
        i64_optional(entities::cron_run::Column::FinishedAtMs),
        string_required(entities::cron_run::Column::Status),
        ColumnDef::new(entities::cron_run::Column::Late)
            .boolean()
            .not_null()
            .to_owned(),
        string_optional(entities::cron_run::Column::TurnId),
        string_optional(entities::cron_run::Column::RunId),
        string_optional(entities::cron_run::Column::Error),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::cron_run::Entity,
                entities::cron_run::Column::ScheduleId,
            )
            .to(
                entities::cron_schedule::Entity,
                entities::cron_schedule::Column::Id,
            )
            .on_delete(ForeignKeyAction::Cascade),
    );
    table
}

async fn create_schedule_indexes(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_cron_schedules_session")
            .table(entities::cron_schedule::Entity)
            .col(entities::cron_schedule::Column::SessionId)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_cron_schedules_due")
            .table(entities::cron_schedule::Entity)
            .col(entities::cron_schedule::Column::Status)
            .col(entities::cron_schedule::Column::NextRunAtMs)
            .to_owned(),
    )
    .await
}

async fn create_run_index(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_cron_runs_schedule_started")
            .table(entities::cron_run::Entity)
            .col(entities::cron_run::Column::ScheduleId)
            .col(entities::cron_run::Column::StartedAtMs)
            .to_owned(),
    )
    .await
}
