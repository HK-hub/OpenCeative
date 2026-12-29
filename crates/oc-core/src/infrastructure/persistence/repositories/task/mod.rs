//! SQLite 任务仓储：装配创建/查询与模块化的认领/流转实现。

mod bind;
mod claim;
mod update;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, TaskRepository};
use crate::harness::tasks::{
    INITIAL_TASK_REVISION, TaskBindOutcome, TaskBindWorktreeRequest, TaskClaimOutcome,
    TaskClaimRequest, TaskDraft, TaskItem, TaskStatus, TaskStatusOutcome, TaskUpdateRequest,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, new_id, now_ms, rowid};

/// SQLite 任务仓储实现。
#[derive(Clone)]
pub struct SqliteTaskRepository {
    db: SqliteConn,
}

impl SqliteTaskRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl TaskRepository for SqliteTaskRepository {
    fn create(
        &self,
        session_id: &str,
        draft: TaskDraft,
    ) -> RepoFuture<'_, Result<TaskItem, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let now = now_ms();
            let task = TaskItem {
                id: new_id(),
                session_id,
                subject: draft.subject,
                description: draft.description,
                status: TaskStatus::Pending,
                owner: None,
                worktree: None,
                blocked_by: draft.blocked_by,
                revision: INITIAL_TASK_REVISION,
                created_at_ms: now,
                updated_at_ms: now,
            };
            mappers::task_to_model(&task)?.insert(&db).await?;
            Ok(task)
        })
    }

    fn get(
        &self,
        session_id: &str,
        id: &str,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let model = entities::task::Entity::find_by_id(id)
                .filter(entities::task::Column::SessionId.eq(session_id))
                .one(&db)
                .await?;
            model.map(mappers::task_to_domain).transpose()
        })
    }

    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<TaskItem>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let tasks = load_board(&tx, &session_id).await?;
            tx.commit().await?;
            Ok(tasks)
        })
    }

    fn delete(&self, session_id: &str, id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let tasks = load_board(&tx, &session_id).await?;
            if !tasks.iter().any(|task| task.id == id) {
                tx.commit().await?;
                return Ok(false);
            }
            if tasks
                .iter()
                .any(|task| task.id != id && task.blocked_by.contains(&id))
            {
                return Err(StoreError::InvalidData(
                    "任务仍被其他任务依赖，不能删除".to_owned(),
                ));
            }
            entities::task::Entity::delete_many()
                .filter(entities::task::Column::Id.eq(&id))
                .filter(entities::task::Column::SessionId.eq(&session_id))
                .exec(&tx)
                .await?;
            tx.commit().await?;
            Ok(true)
        })
    }

    fn claim(
        &self,
        request: TaskClaimRequest,
    ) -> RepoFuture<'_, Result<TaskClaimOutcome, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let tasks = load_board(&tx, &request.board_session_id).await?;
            let outcome = claim::claim_in_tx(&tx, &request, &tasks).await?;
            tx.commit().await?;
            Ok(outcome)
        })
    }

    fn update_status(
        &self,
        request: TaskUpdateRequest,
    ) -> RepoFuture<'_, Result<TaskStatusOutcome, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let tasks = load_board(&tx, &request.board_session_id).await?;
            let outcome = update::update_in_tx(&tx, &request, &tasks).await?;
            tx.commit().await?;
            Ok(outcome)
        })
    }

    fn release_owned_by(
        &self,
        board_session_id: &str,
        owner_session_id: &str,
    ) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        let board_session_id = board_session_id.to_owned();
        let owner_session_id = owner_session_id.to_owned();
        Box::pin(
            async move { update::release_owned(&db, &board_session_id, &owner_session_id).await },
        )
    }

    fn bind_worktree(
        &self,
        request: TaskBindWorktreeRequest,
    ) -> RepoFuture<'_, Result<TaskBindOutcome, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move { bind::bind_worktree(&db, &request).await })
    }

    fn clear_worktree_if_pending(
        &self,
        board_session_id: &str,
        task_id: &str,
        worktree_name: &str,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>> {
        let db = self.db.clone();
        let board_session_id = board_session_id.to_owned();
        let task_id = task_id.to_owned();
        let worktree_name = worktree_name.to_owned();
        Box::pin(async move {
            bind::clear_worktree_if_pending(&db, &board_session_id, &task_id, &worktree_name).await
        })
    }
}

pub(super) async fn load_board(
    tx: &DatabaseTransaction,
    session_id: &str,
) -> Result<Vec<TaskItem>, StoreError> {
    let models = entities::task::Entity::find()
        .filter(entities::task::Column::SessionId.eq(session_id))
        .order_by_asc(entities::task::Column::CreatedAtMs)
        .order_by_asc(rowid())
        .all(tx)
        .await?;
    models
        .into_iter()
        .map(mappers::task_to_domain)
        .collect::<Result<Vec<_>, _>>()
}

pub(super) async fn reload_task(
    tx: &DatabaseTransaction,
    board_session_id: &str,
    id: &str,
) -> Result<Option<TaskItem>, StoreError> {
    let model = entities::task::Entity::find_by_id(id.to_owned())
        .filter(entities::task::Column::SessionId.eq(board_session_id))
        .one(tx)
        .await?;
    model.map(mappers::task_to_domain).transpose()
}
