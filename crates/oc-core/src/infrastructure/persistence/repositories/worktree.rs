//! SQLite Worktree 注册表仓储：保存/重新激活、按仓库或任务查询与状态更新。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, WorktreeRepository};
use crate::harness::worktree::{WorktreeRecord, WorktreeSaveOutcome, WorktreeStatus};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{now_ms, rowid};

/// SQLite Worktree 注册表仓储实现。
#[derive(Clone)]
pub struct SqliteWorktreeRepository {
    db: SqliteConn,
}

impl SqliteWorktreeRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl WorktreeRepository for SqliteWorktreeRepository {
    fn save(
        &self,
        record: WorktreeRecord,
    ) -> RepoFuture<'_, Result<WorktreeSaveOutcome, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let existing = entities::worktree_record::Entity::find()
                .filter(entities::worktree_record::Column::RepoRoot.eq(&record.repo_root))
                .filter(entities::worktree_record::Column::Name.eq(&record.name))
                .one(&tx)
                .await?;
            let outcome = match existing {
                Some(model) if model.status != WorktreeStatus::Removed.as_str() => {
                    WorktreeSaveOutcome::Duplicate(mappers::worktree_record_to_domain(model)?)
                }
                Some(model) => {
                    let id = model.id.clone();
                    let mut active: entities::worktree_record::ActiveModel = model.into();
                    active.board_session_id = ActiveValue::Set(record.board_session_id.clone());
                    active.path = ActiveValue::Set(record.path.clone());
                    active.branch = ActiveValue::Set(record.branch.clone());
                    active.base_branch = ActiveValue::Set(record.base_branch.clone());
                    active.base_commit = ActiveValue::Set(record.base_commit.clone());
                    active.task_id = ActiveValue::Set(record.task_id.clone());
                    active.status = ActiveValue::Set(WorktreeStatus::Active.as_str().to_owned());
                    active.created_at_ms = ActiveValue::Set(mappers::to_i64(record.created_at_ms));
                    active.updated_at_ms = ActiveValue::Set(mappers::to_i64(record.updated_at_ms));
                    let updated = active.update(&tx).await?;
                    let mut saved = mappers::worktree_record_to_domain(updated)?;
                    saved.id = id;
                    WorktreeSaveOutcome::Saved(saved)
                }
                None => {
                    let inserted = mappers::worktree_record_to_model(&record)
                        .insert(&tx)
                        .await?;
                    WorktreeSaveOutcome::Saved(mappers::worktree_record_to_domain(inserted)?)
                }
            };
            tx.commit().await?;
            Ok(outcome)
        })
    }

    fn get(
        &self,
        repo_root: &str,
        name: &str,
    ) -> RepoFuture<'_, Result<Option<WorktreeRecord>, StoreError>> {
        let db = self.db.clone();
        let repo_root = repo_root.to_owned();
        let name = name.to_owned();
        Box::pin(async move {
            let model = entities::worktree_record::Entity::find()
                .filter(entities::worktree_record::Column::RepoRoot.eq(repo_root))
                .filter(entities::worktree_record::Column::Name.eq(name))
                .one(&db)
                .await?;
            model.map(mappers::worktree_record_to_domain).transpose()
        })
    }

    fn get_by_task(
        &self,
        task_id: &str,
    ) -> RepoFuture<'_, Result<Option<WorktreeRecord>, StoreError>> {
        let db = self.db.clone();
        let task_id = task_id.to_owned();
        Box::pin(async move {
            let model = entities::worktree_record::Entity::find()
                .filter(entities::worktree_record::Column::TaskId.eq(task_id))
                .filter(entities::worktree_record::Column::Status.is_in([
                    WorktreeStatus::Active.as_str(),
                    WorktreeStatus::Kept.as_str(),
                ]))
                .order_by_desc(entities::worktree_record::Column::CreatedAtMs)
                .order_by_desc(rowid())
                .one(&db)
                .await?;
            model.map(mappers::worktree_record_to_domain).transpose()
        })
    }

    fn list(&self, repo_root: &str) -> RepoFuture<'_, Result<Vec<WorktreeRecord>, StoreError>> {
        let db = self.db.clone();
        let repo_root = repo_root.to_owned();
        Box::pin(async move {
            let models = entities::worktree_record::Entity::find()
                .filter(entities::worktree_record::Column::RepoRoot.eq(repo_root))
                .order_by_asc(entities::worktree_record::Column::CreatedAtMs)
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::worktree_record_to_domain)
                .collect()
        })
    }

    fn is_path_referenced(&self, path: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let path = path.to_owned();
        Box::pin(async move {
            let count = entities::worktree::Entity::find()
                .filter(entities::worktree::Column::Path.eq(path))
                .count(&db)
                .await?;
            Ok(count > 0)
        })
    }

    fn update_status(
        &self,
        id: &str,
        status: WorktreeStatus,
    ) -> RepoFuture<'_, Result<Option<WorktreeRecord>, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let Some(model) = entities::worktree_record::Entity::find_by_id(id)
                .one(&db)
                .await?
            else {
                return Ok(None);
            };
            let mut active: entities::worktree_record::ActiveModel = model.into();
            active.status = ActiveValue::Set(status.as_str().to_owned());
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms()));
            let updated = active.update(&db).await?;
            Ok(Some(mappers::worktree_record_to_domain(updated)?))
        })
    }
}
