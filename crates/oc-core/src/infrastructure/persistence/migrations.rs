//! 数据库迁移：使用 sea-query DDL Builder 与 SeaORM 实体写入种子数据。
//!
//! 迁移只向前追加，版本与旧实现（v1–v3）保持兼容；所有表结构、索引、
//! 外键与种子配置均通过构造器生成，不手写 SQL 字符串。

use std::collections::HashSet;

use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Index, Table};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ConnectionTrait, DatabaseConnection, EntityTrait,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::harness::clock::{Clock, SystemClock};
use crate::infrastructure::persistence::entities;

const SCHEMA_MIGRATIONS_TABLE: &str = "schema_migrations";

fn now_ms() -> u64 {
    SystemClock.now_ms()
}

fn i64_now() -> i64 {
    i64::try_from(now_ms()).unwrap_or(i64::MAX)
}

/// 执行全部未应用的迁移。
pub(crate) async fn run_migrations(db: &DatabaseConnection) -> Result<(), StoreError> {
    ensure_migrations_table(db).await?;
    let applied: HashSet<i64> = entities::schema_migration::Entity::find()
        .all(db)
        .await?
        .into_iter()
        .map(|migration| migration.version)
        .collect();

    if !applied.contains(&1) {
        run_migration(db, 1).await?;
    }
    if !applied.contains(&2) {
        run_migration(db, 2).await?;
    }
    if !applied.contains(&3) {
        run_migration(db, 3).await?;
    }
    if !applied.contains(&4) {
        run_migration(db, 4).await?;
    }
    Ok(())
}

async fn ensure_migrations_table(db: &DatabaseConnection) -> Result<(), StoreError> {
    let table = Table::create()
        .table(SCHEMA_MIGRATIONS_TABLE)
        .if_not_exists()
        .col(
            ColumnDef::new("version")
                .big_integer()
                .not_null()
                .primary_key(),
        )
        .col(ColumnDef::new("applied_at_ms").big_integer().not_null())
        .to_owned();
    db.execute(&table).await?;
    Ok(())
}

async fn run_migration(db: &DatabaseConnection, version: i64) -> Result<(), StoreError> {
    let tx = db.begin().await?;
    match version {
        1 => migrate_v1(&tx).await?,
        2 => migrate_v2(&tx).await?,
        3 => migrate_v3(&tx).await?,
        4 => migrate_v4(&tx).await?,
        other => {
            return Err(StoreError::InvalidData(format!(
                "未知数据库迁移版本：{other}"
            )));
        }
    }
    entities::schema_migration::ActiveModel {
        version: ActiveValue::Set(version),
        applied_at_ms: ActiveValue::Set(i64_now()),
    }
    .insert(&tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn execute_ddl<C: ConnectionTrait>(
    connection: &C,
    table: sea_orm::sea_query::TableCreateStatement,
) -> Result<(), StoreError> {
    connection.execute(&table).await?;
    Ok(())
}

async fn create_index<C: ConnectionTrait>(
    connection: &C,
    index: sea_orm::sea_query::IndexCreateStatement,
) -> Result<(), StoreError> {
    connection.execute(&index).await?;
    Ok(())
}

async fn migrate_v1(tx: &sea_orm::DatabaseTransaction) -> Result<(), StoreError> {
    let projects = Table::create()
        .table(entities::project::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::project::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::project::Column::Path)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::project::Column::Name)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::project::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .index(
            Index::create()
                .name("idx_projects_path_unique")
                .col(entities::project::Column::Path)
                .unique(),
        )
        .to_owned();
    execute_ddl(tx, projects).await?;

    let sessions = Table::create()
        .table(entities::session::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::session::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::session::Column::ProjectId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::session::Column::Title)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::session::Column::Cwd)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::session::Column::ControllerClientId)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::session::Column::ControllerLeaseEpoch)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(entities::session::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::session::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::session::Entity,
                    entities::session::Column::ProjectId,
                )
                .to(entities::project::Entity, entities::project::Column::Id),
        )
        .to_owned();
    execute_ddl(tx, sessions).await?;

    let worktrees = Table::create()
        .table(entities::worktree::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::worktree::Column::SessionId)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::worktree::Column::Branch)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::worktree::Column::BaseBranch)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::worktree::Column::Path)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::worktree::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::worktree::Entity,
                    entities::worktree::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, worktrees).await?;

    let events = Table::create()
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
        .to_owned();
    execute_ddl(tx, events).await?;

    let messages = Table::create()
        .table(entities::message::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::message::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::message::Column::SessionId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::message::Column::ParentId)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::message::Column::Role)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::message::Column::ContentJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::message::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::message::Entity,
                    entities::message::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, messages).await?;

    let tool_calls = Table::create()
        .table(entities::tool_call::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::tool_call::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::tool_call::Column::SessionId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::tool_call::Column::RunId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::tool_call::Column::Name)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::tool_call::Column::ArgumentsJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::tool_call::Column::Status)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::tool_call::Column::TicketId)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::tool_call::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::tool_call::Entity,
                    entities::tool_call::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, tool_calls).await?;

    let approvals = Table::create()
        .table(entities::approval::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::approval::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::approval::Column::SessionId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::approval::Column::ToolCallId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::approval::Column::Risk)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::approval::Column::Summary)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::approval::Column::ExpiresAtMs)
                .big_integer()
                .null(),
        )
        .col(
            ColumnDef::new(entities::approval::Column::Decision)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::approval::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::approval::Entity,
                    entities::approval::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, approvals).await?;

    let compactions = Table::create()
        .table(entities::compaction::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::compaction::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::compaction::Column::SessionId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::compaction::Column::Summary)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::compaction::Column::FirstKeptMessageId)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::compaction::Column::TokensBefore)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::compaction::Column::SystemSnapshotJson)
                .text()
                .null(),
        )
        .col(
            ColumnDef::new(entities::compaction::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    entities::compaction::Entity,
                    entities::compaction::Column::SessionId,
                )
                .to(entities::session::Entity, entities::session::Column::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned();
    execute_ddl(tx, compactions).await?;

    let provider_configs = Table::create()
        .table(entities::provider_config::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::provider_config::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::Provider)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::Protocol)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::BaseUrl)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::CredentialRef)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::ConfigJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::provider_config::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned();
    execute_ddl(tx, provider_configs).await?;

    let settings = Table::create()
        .table(entities::setting::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::setting::Column::Key)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::setting::Column::ValueJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::setting::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned();
    execute_ddl(tx, settings).await?;
    Ok(())
}

async fn migrate_v2(tx: &sea_orm::DatabaseTransaction) -> Result<(), StoreError> {
    let alter = Table::alter()
        .table(entities::message::Entity)
        .add_column(
            ColumnDef::new(entities::message::Column::ToolCallsJson)
                .text()
                .not_null()
                .default("[]"),
        )
        .to_owned();
    tx.execute(&alter).await?;
    let alter = Table::alter()
        .table(entities::message::Entity)
        .add_column(
            ColumnDef::new(entities::message::Column::ToolCallId)
                .string()
                .null(),
        )
        .to_owned();
    tx.execute(&alter).await?;
    Ok(())
}

async fn migrate_v3(tx: &sea_orm::DatabaseTransaction) -> Result<(), StoreError> {
    let definitions = Table::create()
        .table(entities::config_definition::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::config_definition::Column::ConfigKey)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::Category)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::TagsJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::ValueType)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::DefaultValueJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::Description)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::ConstraintsJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::IsSecretRef)
                .boolean()
                .not_null()
                .default(false),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::IsEditable)
                .boolean()
                .not_null()
                .default(true),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_definition::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned();
    execute_ddl(tx, definitions).await?;

    let values = Table::create()
        .table(entities::config_value::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::config_value::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::config_value::Column::ConfigKey)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_value::Column::ScopeType)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_value::Column::ScopeId)
                .string()
                .not_null()
                .default(""),
        )
        .col(
            ColumnDef::new(entities::config_value::Column::ValueJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_value::Column::Version)
                .big_integer()
                .not_null()
                .default(1),
        )
        .col(
            ColumnDef::new(entities::config_value::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_value::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .index(
            Index::create()
                .name("uq_config_values_scope")
                .col(entities::config_value::Column::ConfigKey)
                .col(entities::config_value::Column::ScopeType)
                .col(entities::config_value::Column::ScopeId)
                .unique(),
        )
        .to_owned();
    execute_ddl(tx, values).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_config_values_scope")
            .table(entities::config_value::Entity)
            .col(entities::config_value::Column::ScopeType)
            .col(entities::config_value::Column::ScopeId)
            .to_owned(),
    )
    .await?;

    let history = Table::create()
        .table(entities::config_history::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::config_history::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::ConfigKey)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::ScopeType)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::ScopeId)
                .string()
                .not_null()
                .default(""),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::OldValueJson)
                .text()
                .null(),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::NewValueJson)
                .text()
                .null(),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::Actor)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::Reason)
                .text()
                .null(),
        )
        .col(
            ColumnDef::new(entities::config_history::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned();
    execute_ddl(tx, history).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_config_history_key")
            .table(entities::config_history::Entity)
            .col(entities::config_history::Column::ConfigKey)
            .col(entities::config_history::Column::CreatedAtMs)
            .to_owned(),
    )
    .await?;

    seed_configs(tx, v3_seeds()).await?;
    Ok(())
}

async fn migrate_v4(tx: &sea_orm::DatabaseTransaction) -> Result<(), StoreError> {
    let snapshots = Table::create()
        .table(entities::run_snapshot::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::run_snapshot::Column::RunId)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::Version)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::SessionId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::TurnId)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::Phase)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::ModelCalls)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::PendingToolCallsJson)
                .text()
                .not_null()
                .default("[]"),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::Completed)
                .boolean()
                .not_null()
                .default(false),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::FailureReason)
                .text()
                .null(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::run_snapshot::Column::UpdatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned();
    execute_ddl(tx, snapshots).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_run_snapshots_incomplete")
            .table(entities::run_snapshot::Entity)
            .col(entities::run_snapshot::Column::Completed)
            .col(entities::run_snapshot::Column::UpdatedAtMs)
            .to_owned(),
    )
    .await?;

    let outbox = Table::create()
        .table(entities::outbox_event::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::outbox_event::Column::Id)
                .big_integer()
                .not_null()
                .auto_increment()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::Topic)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::PayloadJson)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::outbox_event::Column::DispatchedAtMs)
                .big_integer()
                .null(),
        )
        .to_owned();
    execute_ddl(tx, outbox).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_outbox_events_pending")
            .table(entities::outbox_event::Entity)
            .col(entities::outbox_event::Column::DispatchedAtMs)
            .col(entities::outbox_event::Column::Id)
            .to_owned(),
    )
    .await?;

    let spills = Table::create()
        .table(entities::spill::Entity)
        .if_not_exists()
        .col(
            ColumnDef::new(entities::spill::Column::Id)
                .string()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::SessionId)
                .string()
                .null(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::ToolName)
                .string()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::Content)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(entities::spill::Column::CreatedAtMs)
                .big_integer()
                .not_null(),
        )
        .to_owned();
    execute_ddl(tx, spills).await?;

    let approval_columns = [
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
    ];
    for column in approval_columns {
        let alter = Table::alter()
            .table(entities::approval::Entity)
            .add_column(column)
            .to_owned();
        tx.execute(&alter).await?;
    }

    seed_configs(tx, v4_seeds()).await?;
    Ok(())
}

struct SeedConfig {
    key: &'static str,
    category: &'static str,
    tags_json: &'static str,
    value_type: &'static str,
    default_value_json: &'static str,
    description: &'static str,
    constraints_json: &'static str,
    is_secret_ref: bool,
}

async fn seed_configs(
    tx: &sea_orm::DatabaseTransaction,
    seeds: Vec<SeedConfig>,
) -> Result<(), StoreError> {
    let now = i64_now();
    for seed in seeds {
        entities::config_definition::ActiveModel {
            config_key: ActiveValue::Set(seed.key.to_owned()),
            category: ActiveValue::Set(seed.category.to_owned()),
            tags_json: ActiveValue::Set(seed.tags_json.to_owned()),
            value_type: ActiveValue::Set(seed.value_type.to_owned()),
            default_value_json: ActiveValue::Set(seed.default_value_json.to_owned()),
            description: ActiveValue::Set(seed.description.to_owned()),
            constraints_json: ActiveValue::Set(seed.constraints_json.to_owned()),
            is_secret_ref: ActiveValue::Set(seed.is_secret_ref),
            is_editable: ActiveValue::Set(true),
            created_at_ms: ActiveValue::Set(now),
            updated_at_ms: ActiveValue::Set(now),
        }
        .insert(tx)
        .await?;
    }
    Ok(())
}

fn v3_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "execution.environment",
            category: "execution",
            tags_json: r#"["execution","sandbox","security"]"#,
            value_type: "enum",
            default_value_json: r#""native""#,
            description: "执行环境：native 在真实本机环境执行；sandboxed 在受控沙箱环境执行",
            constraints_json: r#"{"allowed_values":["native","sandboxed"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "execution.sandbox.filesystem",
            category: "execution",
            tags_json: r#"["sandbox","filesystem"]"#,
            value_type: "enum",
            default_value_json: r#""workspace_write""#,
            description: "沙箱环境文件系统档位（仅 sandboxed 生效）",
            constraints_json: r#"{"allowed_values":["read_only","workspace_write","full_access"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.auto_compact",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "boolean",
            default_value_json: "true",
            description: "是否在模型上下文接近阈值时自动压缩",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.context_window_tokens",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "128000",
            description: "模型上下文窗口估算上限",
            constraints_json: r#"{"min":1024}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.reserve_tokens",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "16000",
            description: "为模型输出预留的 token 预算",
            constraints_json: r#"{"min":0}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.keep_recent_tokens",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "20000",
            description: "压缩时保留最近消息的 token 预算",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.default_model",
            category: "harness",
            tags_json: r#"["provider","model"]"#,
            value_type: "string",
            default_value_json: r#""gpt-4o-mini""#,
            description: "默认模型标识",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "tools.command_timeout_ms",
            category: "tools",
            tags_json: r#"["tools","timeout"]"#,
            value_type: "duration_ms",
            default_value_json: "120000",
            description: "单条命令默认超时时间（毫秒）",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "tools.max_tool_output_chars",
            category: "tools",
            tags_json: r#"["tools","context"]"#,
            value_type: "integer",
            default_value_json: "32768",
            description: "工具输出进入上下文前的最大字符数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.openai.api_key",
            category: "provider",
            tags_json: r#"["provider","credential"]"#,
            value_type: "credential_ref",
            default_value_json: r#""""#,
            description: "OpenAI 兼容端点 API Key 的凭据引用（禁止明文）",
            constraints_json: "{}",
            is_secret_ref: true,
        },
    ]
}

fn v4_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "provider.protocol",
            category: "provider",
            tags_json: r#"["provider","protocol"]"#,
            value_type: "enum",
            default_value_json: r#""openai_chat""#,
            description: "模型协议适配器：openai_chat、openai_responses 或 anthropic_messages",
            constraints_json: r#"{"allowed_values":["openai_chat","openai_responses","anthropic_messages"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.openai.base_url",
            category: "provider",
            tags_json: r#"["provider","openai"]"#,
            value_type: "string",
            default_value_json: r#""https://api.openai.com/v1""#,
            description: "OpenAI Chat/Responses 协议 base URL",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.anthropic.base_url",
            category: "provider",
            tags_json: r#"["provider","anthropic"]"#,
            value_type: "string",
            default_value_json: r#""https://api.anthropic.com""#,
            description: "Anthropic Messages 协议 base URL",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.anthropic.api_key",
            category: "provider",
            tags_json: r#"["provider","credential"]"#,
            value_type: "credential_ref",
            default_value_json: r#""""#,
            description: "Anthropic API Key 的凭据引用（禁止明文）",
            constraints_json: "{}",
            is_secret_ref: true,
        },
        SeedConfig {
            key: "harness.system_prompt",
            category: "harness",
            tags_json: r#"["prompt","system"]"#,
            value_type: "string",
            default_value_json: r#""你是 OpenCreative 的本地编码助手。请先理解工作区，再使用工具完成任务；修改文件前优先阅读相关代码，并在完成后如实报告结果。""#,
            description: "每次模型请求注入的系统提示词",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "agent.max_model_calls",
            category: "harness",
            tags_json: r#"["agent","budget"]"#,
            value_type: "integer",
            default_value_json: "16",
            description: "单次 Agent run 允许的最大模型调用次数",
            constraints_json: r#"{"min":1,"max":256}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.max_compaction_input_chars",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "65536",
            description: "生成压缩摘要时传给模型的最大字符数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "tools.max_file_read_bytes",
            category: "tools",
            tags_json: r#"["tools","filesystem"]"#,
            value_type: "integer",
            default_value_json: "262144",
            description: "单次读取文件的最大字节数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "tools.max_list_entries",
            category: "tools",
            tags_json: r#"["tools","filesystem"]"#,
            value_type: "integer",
            default_value_json: "1000",
            description: "单次目录列举的最大条目数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "mcp.servers",
            category: "extension",
            tags_json: r#"["mcp","extensions"]"#,
            value_type: "json",
            default_value_json: "[]",
            description: "MCP 服务器配置列表（名称、传输方式与启动参数）",
            constraints_json: "{}",
            is_secret_ref: false,
        },
    ]
}
