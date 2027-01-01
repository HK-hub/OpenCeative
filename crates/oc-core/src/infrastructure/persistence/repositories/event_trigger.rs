//! SQLite 事件触发仓储：CRUD、事件匹配与冷却 CAS。

use sea_orm::sea_query::{Condition, Expr};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::domain::error::StoreError;
use crate::domain::repositories::{EventTriggerRepository, RepoFuture};
use crate::harness::event_trigger::EventTrigger;
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::rowid;

/// SQLite 事件触发仓储实现。
#[derive(Clone)]
pub struct SqliteEventTriggerRepository {
    db: SqliteConn,
}

impl SqliteEventTriggerRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl EventTriggerRepository for SqliteEventTriggerRepository {
    fn create(&self, trigger: EventTrigger) -> RepoFuture<'_, Result<EventTrigger, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            mappers::event_trigger_to_model(&trigger)
                .insert(&db)
                .await?;
            Ok(trigger)
        })
    }

    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<EventTrigger>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::event_trigger::Entity::find()
                .filter(entities::event_trigger::Column::SessionId.eq(session_id))
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::event_trigger_to_domain)
                .collect()
        })
    }

    fn delete(&self, session_id: &str, id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let result = entities::event_trigger::Entity::delete_many()
                .filter(entities::event_trigger::Column::Id.eq(id))
                .filter(entities::event_trigger::Column::SessionId.eq(session_id))
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }

    fn list_enabled_for_event(
        &self,
        session_id: &str,
        event_name: &str,
    ) -> RepoFuture<'_, Result<Vec<EventTrigger>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let event_name = event_name.to_owned();
        Box::pin(async move {
            let models = entities::event_trigger::Entity::find()
                .filter(entities::event_trigger::Column::SessionId.eq(session_id))
                .filter(entities::event_trigger::Column::EventName.eq(event_name))
                .filter(entities::event_trigger::Column::Enabled.eq(true))
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::event_trigger_to_domain)
                .collect()
        })
    }

    fn claim_fire(
        &self,
        id: &str,
        now_ms: u64,
        cooldown_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let cutoff = now_ms.saturating_sub(cooldown_ms);
            let ready = Condition::any()
                .add(entities::event_trigger::Column::LastFiredAtMs.is_null())
                .add(entities::event_trigger::Column::LastFiredAtMs.lte(mappers::to_i64(cutoff)));
            let result = entities::event_trigger::Entity::update_many()
                .col_expr(
                    entities::event_trigger::Column::LastFiredAtMs,
                    Expr::value(Some(mappers::to_i64(now_ms))),
                )
                .col_expr(
                    entities::event_trigger::Column::UpdatedAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::event_trigger::Column::Id.eq(id))
                .filter(entities::event_trigger::Column::Enabled.eq(true))
                .filter(ready)
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }
}
