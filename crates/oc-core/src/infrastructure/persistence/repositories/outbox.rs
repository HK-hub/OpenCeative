//! SQLite Outbox 仓储实现。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait, IntoActiveModel,
    QueryFilter, QueryOrder, QuerySelect,
};

use crate::domain::error::StoreError;
use crate::domain::models::OutboxEvent;
use crate::domain::repositories::{OutboxRepository, RepoFuture};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::constants::{OUTBOX_DEFAULT_PAGE_LIMIT, OUTBOX_MAX_PAGE_LIMIT};
use super::helpers::now_ms;

/// SQLite Outbox 仓储实现。
#[derive(Clone)]
pub struct SqliteOutboxRepository {
    db: DatabaseConnection,
}

impl SqliteOutboxRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl OutboxRepository for SqliteOutboxRepository {
    fn list_pending(&self, limit: u32) -> RepoFuture<'_, Result<Vec<OutboxEvent>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let page_size = if limit == 0 {
                OUTBOX_DEFAULT_PAGE_LIMIT
            } else {
                limit.min(OUTBOX_MAX_PAGE_LIMIT)
            };
            let models = entities::outbox_event::Entity::find()
                .filter(entities::outbox_event::Column::DispatchedAtMs.eq(Option::<i64>::None))
                .order_by_asc(entities::outbox_event::Column::Id)
                .limit(u64::from(page_size))
                .all(&db)
                .await?;
            let mut events = Vec::with_capacity(models.len());
            for model in models {
                events.push(OutboxEvent {
                    id: model.id,
                    topic: model.topic,
                    payload: serde_json::from_str(&model.payload_json)?,
                    created_at_ms: mappers::to_u64(model.created_at_ms),
                });
            }
            Ok(events)
        })
    }

    fn mark_dispatched(&self, id: i64) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            if let Some(model) = entities::outbox_event::Entity::find_by_id(id)
                .one(&db)
                .await?
            {
                let mut active = model.into_active_model();
                active.dispatched_at_ms = ActiveValue::Set(Some(mappers::to_i64(now_ms())));
                active.update(&db).await?;
            }
            Ok(())
        })
    }
}
