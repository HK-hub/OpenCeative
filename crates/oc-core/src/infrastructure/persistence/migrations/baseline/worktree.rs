//! 基线 worktree 注册表：worktree_records 及仓库/任务查询索引。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_pk, string_required, text_optional,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table
        .table(entities::worktree_record::Entity)
        .if_not_exists();
    for column in [
        string_pk(entities::worktree_record::Column::Id),
        string_required(entities::worktree_record::Column::Name),
        string_required(entities::worktree_record::Column::BoardSessionId),
        string_required(entities::worktree_record::Column::RepoRoot),
        string_required(entities::worktree_record::Column::Path),
        string_required(entities::worktree_record::Column::Branch),
        string_required(entities::worktree_record::Column::BaseBranch),
        string_required(entities::worktree_record::Column::BaseCommit),
        text_optional(entities::worktree_record::Column::TaskId),
        string_required(entities::worktree_record::Column::Status),
        i64_required(entities::worktree_record::Column::CreatedAtMs),
        i64_required(entities::worktree_record::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    execute_ddl(tx, table).await?;
    create_indexes(tx).await
}

async fn create_indexes(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .unique()
            .name("uq_worktree_records_repo_name")
            .table(entities::worktree_record::Entity)
            .col(entities::worktree_record::Column::RepoRoot)
            .col(entities::worktree_record::Column::Name)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_worktree_records_task_status")
            .table(entities::worktree_record::Entity)
            .col(entities::worktree_record::Column::TaskId)
            .col(entities::worktree_record::Column::Status)
            .to_owned(),
    )
    .await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_worktree_records_repo_created")
            .table(entities::worktree_record::Entity)
            .col(entities::worktree_record::Column::RepoRoot)
            .col(entities::worktree_record::Column::CreatedAtMs)
            .to_owned(),
    )
    .await
}
