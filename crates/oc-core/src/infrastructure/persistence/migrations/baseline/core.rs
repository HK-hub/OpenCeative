//! 基线核心表：projects、sessions、worktrees。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_optional, string_pk, string_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    execute_ddl(tx, projects_table()).await?;
    execute_ddl(tx, sessions_table()).await?;
    execute_ddl(tx, worktrees_table()).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_sessions_parent")
            .table(entities::session::Entity)
            .col(entities::session::Column::ParentSessionId)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_sessions_forked_from")
            .table(entities::session::Entity)
            .col(entities::session::Column::ForkedFromSessionId)
            .to_owned(),
    )
    .await
}

fn projects_table() -> sea_orm::sea_query::TableCreateStatement {
    Table::create()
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
        .to_owned()
}

fn sessions_table() -> sea_orm::sea_query::TableCreateStatement {
    let mut table = Table::create();
    table.table(entities::session::Entity).if_not_exists();
    for column in [
        string_pk(entities::session::Column::Id),
        string_required(entities::session::Column::ProjectId),
        string_required(entities::session::Column::Mode),
        string_optional(entities::session::Column::AgentProfile),
        string_required(entities::session::Column::Title),
        string_required(entities::session::Column::Cwd),
        ColumnDef::new(entities::session::Column::AdditionalDirs)
            .text()
            .not_null()
            .default("[]")
            .to_owned(),
        string_optional(entities::session::Column::ParentSessionId),
        ColumnDef::new(entities::session::Column::DelegationDepth)
            .big_integer()
            .not_null()
            .default(0)
            .to_owned(),
        string_optional(entities::session::Column::ControllerClientId),
        ColumnDef::new(entities::session::Column::ControllerLeaseEpoch)
            .big_integer()
            .not_null()
            .default(0)
            .to_owned(),
        string_optional(entities::session::Column::ForkedFromSessionId),
        string_optional(entities::session::Column::ForkedFromMessageId),
        ColumnDef::new(entities::session::Column::ForkedAtMs)
            .big_integer()
            .null()
            .to_owned(),
        ColumnDef::new(entities::session::Column::Archived)
            .boolean()
            .not_null()
            .default(false)
            .to_owned(),
        ColumnDef::new(entities::session::Column::Deleted)
            .boolean()
            .not_null()
            .default(false)
            .to_owned(),
        i64_required(entities::session::Column::CreatedAtMs),
        i64_required(entities::session::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::session::Entity,
                entities::session::Column::ProjectId,
            )
            .to(entities::project::Entity, entities::project::Column::Id),
    );
    table
}

fn worktrees_table() -> sea_orm::sea_query::TableCreateStatement {
    Table::create()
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
        .to_owned()
}
