//! SQLite 事件仓储实现。

use oc_protocol::{Event, EventKind, ListEventsResult};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, TransactionTrait};
use serde_json::Value;

use crate::domain::error::StoreError;
use crate::domain::repositories::{EventRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, ensure_session_exists, now_ms};

/// SQLite 事件仓储实现。
#[derive(Clone)]
pub struct SqliteEventRepository {
    db: SqliteConn,
}

impl SqliteEventRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl EventRepository for SqliteEventRepository {
    fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> RepoFuture<'_, Result<Event, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let now = now_ms();
            let seq =
                append_event_in_connection(&tx, &session_id, kind, payload.clone(), now).await?;
            tx.commit().await?;
            Ok(Event {
                seq,
                session_id,
                kind,
                payload,
                created_at_ms: now,
            })
        })
    }

    fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: u32,
    ) -> RepoFuture<'_, Result<ListEventsResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let models = entities::event::Entity::find()
                .filter(entities::event::Column::SessionId.eq(&session_id))
                .filter(entities::event::Column::Seq.gt(mappers::to_i64(after_seq)))
                .order_by_asc(entities::event::Column::Seq)
                .limit(u64::from(limit.max(1)))
                .all(&db)
                .await?;
            let events: Vec<Event> = models
                .into_iter()
                .map(mappers::event_to_domain)
                .collect::<Result<_, _>>()?;
            let next_after_seq = events.last().map_or(after_seq, |event| event.seq);
            Ok(ListEventsResult {
                events,
                next_after_seq,
                requires_snapshot: false,
            })
        })
    }
}
