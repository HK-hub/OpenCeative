//! SQLite 任务仓储：创建、按会话列举、状态更新。

use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, TaskRepository};
use crate::harness::tasks::{TaskDraft, TaskItem, TaskStatus};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, new_id, now_ms};

/// SQLite 任务仓储实现。
#[derive(Clone)]
pub struct SqliteTaskRepository {
    db: DatabaseConnection,
}

impl SqliteTaskRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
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
                blocked_by: draft.blocked_by,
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
            let models = entities::task::Entity::find()
                .filter(entities::task::Column::SessionId.eq(session_id))
                .order_by_asc(entities::task::Column::CreatedAtMs)
                .order_by_asc(entities::task::Column::Id)
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::task_to_domain)
                .collect::<Result<Vec<_>, _>>()
        })
    }

    fn update_status(
        &self,
        session_id: &str,
        id: &str,
        status: TaskStatus,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let model = entities::task::Entity::find_by_id(id)
                .filter(entities::task::Column::SessionId.eq(session_id))
                .one(&db)
                .await?;
            let Some(model) = model else {
                return Ok(None);
            };
            let mut active: entities::task::ActiveModel = model.into();
            active.status = sea_orm::ActiveValue::Set(status.as_str().to_owned());
            active.updated_at_ms =
                sea_orm::ActiveValue::Set(i64::try_from(now_ms()).unwrap_or(i64::MAX));
            let updated = active.update(&db).await?;
            Ok(Some(mappers::task_to_domain(updated)?))
        })
    }
}
