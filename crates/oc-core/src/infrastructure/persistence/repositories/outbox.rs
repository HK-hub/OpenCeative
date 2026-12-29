//! SQLite Outbox 仓储实现：到期查询、成功标记、重试退避与死信。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter,
    QueryOrder, QuerySelect,
};

use crate::domain::error::StoreError;
use crate::domain::models::OutboxEvent;
use crate::domain::repositories::{OutboxRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::constants::{OUTBOX_DEFAULT_PAGE_LIMIT, OUTBOX_MAX_PAGE_LIMIT};

/// SQLite Outbox 仓储实现。
#[derive(Clone)]
pub struct SqliteOutboxRepository {
    db: SqliteConn,
}

impl SqliteOutboxRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl OutboxRepository for SqliteOutboxRepository {
    fn list_due(
        &self,
        now_ms: u64,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<OutboxEvent>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let page_size = if limit == 0 {
                OUTBOX_DEFAULT_PAGE_LIMIT
            } else {
                limit.min(OUTBOX_MAX_PAGE_LIMIT)
            };
            let models = entities::outbox_event::Entity::find()
                .filter(entities::outbox_event::Column::DispatchedAtMs.is_null())
                .filter(entities::outbox_event::Column::DeadAtMs.is_null())
                .filter(entities::outbox_event::Column::AvailableAtMs.lte(mappers::to_i64(now_ms)))
                .order_by_asc(entities::outbox_event::Column::Id)
                .limit(u64::from(page_size))
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::outbox_event_to_domain)
                .collect()
        })
    }

    fn get(&self, id: i64) -> RepoFuture<'_, Result<Option<OutboxEvent>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let model = entities::outbox_event::Entity::find_by_id(id)
                .one(&db)
                .await?;
            model.map(mappers::outbox_event_to_domain).transpose()
        })
    }

    fn mark_dispatched(&self, id: i64, now_ms: u64) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let mut active = load_for_update(&db, id).await?;
            active.dispatched_at_ms = ActiveValue::Set(Some(mappers::to_i64(now_ms)));
            active.update(&db).await?;
            Ok(())
        })
    }

    fn mark_retry(
        &self,
        id: i64,
        attempts: u32,
        available_at_ms: u64,
        error: &str,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let error = error.to_owned();
        Box::pin(async move {
            let mut active = load_for_update(&db, id).await?;
            active.attempts = ActiveValue::Set(i32::try_from(attempts).unwrap_or(i32::MAX));
            active.available_at_ms = ActiveValue::Set(mappers::to_i64(available_at_ms));
            active.last_error = ActiveValue::Set(Some(error));
            active.update(&db).await?;
            Ok(())
        })
    }

    fn mark_dead(
        &self,
        id: i64,
        attempts: u32,
        dead_at_ms: u64,
        error: &str,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let error = error.to_owned();
        Box::pin(async move {
            let mut active = load_for_update(&db, id).await?;
            active.attempts = ActiveValue::Set(i32::try_from(attempts).unwrap_or(i32::MAX));
            active.dead_at_ms = ActiveValue::Set(Some(mappers::to_i64(dead_at_ms)));
            active.last_error = ActiveValue::Set(Some(error));
            active.update(&db).await?;
            Ok(())
        })
    }
}

async fn load_for_update(
    db: &SqliteConn,
    id: i64,
) -> Result<entities::outbox_event::ActiveModel, StoreError> {
    entities::outbox_event::Entity::find_by_id(id)
        .one(db)
        .await?
        .map(IntoActiveModel::into_active_model)
        .ok_or_else(|| StoreError::NotFound(format!("Outbox 事件不存在：{id}")))
}
