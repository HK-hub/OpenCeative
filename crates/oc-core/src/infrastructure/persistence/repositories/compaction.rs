//! SQLite 压缩仓储实现（记录与 ContextCompacted 事件同事务追加）。

use oc_protocol::{Compaction, EventKind};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, TransactionTrait,
};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::{CompactionRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, ensure_session_exists, new_id, now_ms, rowid};

/// SQLite 压缩仓储实现。
#[derive(Clone)]
pub struct SqliteCompactionRepository {
    db: SqliteConn,
}

impl SqliteCompactionRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl CompactionRepository for SqliteCompactionRepository {
    fn append_compaction(
        &self,
        session_id: &str,
        compaction: Compaction,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let compaction_id = new_id();
            let now = now_ms();
            mappers::compaction_to_model(
                compaction_id.clone(),
                session_id.clone(),
                &compaction,
                now,
            )?
            .insert(&tx)
            .await?;
            let trigger = compaction
                .system_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.get(event_payload::COMPACTION_TRIGGER))
                .cloned();
            let payload = json!({
                event_payload::COMPACTION_ID: compaction_id,
                event_payload::COMPACTION_TRIGGER: trigger,
                event_payload::FIRST_KEPT_MESSAGE_ID: compaction.first_kept_message_id,
                event_payload::TOKENS_BEFORE: compaction.tokens_before,
                event_payload::SUMMARY: compaction.summary,
            });
            append_event_in_connection(&tx, &session_id, EventKind::ContextCompacted, payload, now)
                .await?;
            tx.commit().await?;
            Ok(())
        })
    }

    fn latest_compaction(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<Compaction>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let model = entities::compaction::Entity::find()
                .filter(entities::compaction::Column::SessionId.eq(&session_id))
                .order_by_desc(entities::compaction::Column::CreatedAtMs)
                .order_by_desc(rowid())
                .one(&db)
                .await?;
            model.map(mappers::compaction_to_domain).transpose()
        })
    }
}
