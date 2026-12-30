//! SQLite 后台任务仓储：运行中插入、终态写回、查询与中断恢复。

use sea_orm::sea_query::Expr;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};

use crate::domain::error::StoreError;
use crate::domain::repositories::{BackgroundTaskRepository, RepoFuture};
use crate::harness::background::{
    BackgroundStatus, BackgroundTaskFinish, BackgroundTaskRecord, BackgroundTaskSnapshot,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

/// SQLite 后台任务仓储实现。
#[derive(Clone)]
pub struct SqliteBackgroundTaskRepository {
    db: SqliteConn,
}

impl SqliteBackgroundTaskRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl BackgroundTaskRepository for SqliteBackgroundTaskRepository {
    fn insert_running(
        &self,
        snapshot: &BackgroundTaskSnapshot,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let model = mappers::background_task_to_model(snapshot);
        Box::pin(async move {
            model.insert(&db).await?;
            Ok(())
        })
    }

    fn finish(&self, finish: &BackgroundTaskFinish) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let finish = finish.clone();
        Box::pin(async move {
            let Some(model) = entities::background_task::Entity::find_by_id(finish.id.clone())
                .one(&db)
                .await?
            else {
                return Err(StoreError::NotFound(format!(
                    "后台任务记录不存在：{}",
                    finish.id
                )));
            };
            let mut active: entities::background_task::ActiveModel = model.into();
            active.status = sea_orm::ActiveValue::Set(finish.status.as_str().to_owned());
            active.exit_code = sea_orm::ActiveValue::Set(finish.exit_code);
            active.finished_at_ms =
                sea_orm::ActiveValue::Set(Some(mappers::to_i64(finish.finished_at_ms)));
            active.total_bytes = sea_orm::ActiveValue::Set(mappers::to_i64(finish.total_bytes));
            active.output_truncated = sea_orm::ActiveValue::Set(finish.output_truncated);
            active.output = sea_orm::ActiveValue::Set(finish.output);
            active.update(&db).await?;
            Ok(())
        })
    }

    fn get(&self, id: &str) -> RepoFuture<'_, Result<Option<BackgroundTaskRecord>, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let model = entities::background_task::Entity::find_by_id(id)
                .one(&db)
                .await?;
            model.map(mappers::background_task_to_domain).transpose()
        })
    }

    fn list_by_session(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<BackgroundTaskRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::background_task::Entity::find()
                .filter(entities::background_task::Column::SessionId.eq(session_id))
                .order_by_asc(entities::background_task::Column::StartedAtMs)
                .order_by_asc(entities::background_task::Column::Id)
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::background_task_to_domain)
                .collect()
        })
    }

    fn mark_running_interrupted(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let result = entities::background_task::Entity::update_many()
                .col_expr(
                    entities::background_task::Column::Status,
                    Expr::value(BackgroundStatus::Interrupted.as_str()),
                )
                .col_expr(
                    entities::background_task::Column::FinishedAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(
                    entities::background_task::Column::Status
                        .eq(BackgroundStatus::Running.as_str()),
                )
                .exec(&db)
                .await?;
            Ok(result.rows_affected)
        })
    }

    fn list_undelivered_terminal(
        &self,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<BackgroundTaskRecord>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::background_task::Entity::find()
                .filter(
                    entities::background_task::Column::Status
                        .ne(BackgroundStatus::Running.as_str()),
                )
                .filter(entities::background_task::Column::DeliveredAtMs.is_null())
                .order_by_asc(entities::background_task::Column::StartedAtMs)
                .order_by_asc(entities::background_task::Column::Id)
                .limit(u64::from(limit))
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::background_task_to_domain)
                .collect()
        })
    }

    fn mark_delivered(&self, id: &str, now_ms: u64) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            entities::background_task::Entity::update_many()
                .col_expr(
                    entities::background_task::Column::DeliveredAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::background_task::Column::Id.eq(id))
                .exec(&db)
                .await?;
            Ok(())
        })
    }
}
