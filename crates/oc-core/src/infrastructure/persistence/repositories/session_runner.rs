//! SQLite 会话唤醒 doorbell 仓储：幂等写入、原子取出与待恢复会话扫描。

use std::collections::BTreeSet;

use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, TransactionTrait};

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, SessionRunnerRepository, WakeSource};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

/// SQLite 会话唤醒 doorbell 仓储实现。
#[derive(Clone)]
pub struct SqliteSessionRunnerRepository {
    db: SqliteConn,
}

impl SqliteSessionRunnerRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SessionRunnerRepository for SqliteSessionRunnerRepository {
    fn mark_wake(
        &self,
        session_id: &str,
        source: WakeSource,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let model = entities::session_wakeup::ActiveModel {
                session_id: ActiveValue::Set(session_id),
                source: ActiveValue::Set(mappers::wake_source_to_str(source).to_owned()),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms)),
            };
            let conflict = OnConflict::columns([
                entities::session_wakeup::Column::SessionId,
                entities::session_wakeup::Column::Source,
            ])
            .update_columns([entities::session_wakeup::Column::CreatedAtMs])
            .to_owned();
            entities::session_wakeup::Entity::insert(model)
                .on_conflict(conflict)
                .exec(&db)
                .await?;
            Ok(())
        })
    }

    fn list_wakes(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<WakeSource>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::session_wakeup::Entity::find()
                .filter(entities::session_wakeup::Column::SessionId.eq(session_id))
                .order_by_asc(entities::session_wakeup::Column::Source)
                .all(&db)
                .await?;
            models.into_iter().map(mappers::wakeup_to_source).collect()
        })
    }

    fn take_wakes(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<WakeSource>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let models = entities::session_wakeup::Entity::find()
                .filter(entities::session_wakeup::Column::SessionId.eq(session_id.as_str()))
                .order_by_asc(entities::session_wakeup::Column::Source)
                .all(&tx)
                .await?;
            entities::session_wakeup::Entity::delete_many()
                .filter(entities::session_wakeup::Column::SessionId.eq(session_id))
                .exec(&tx)
                .await?;
            tx.commit().await?;
            models.into_iter().map(mappers::wakeup_to_source).collect()
        })
    }

    fn list_wake_sessions(&self) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::session_wakeup::Entity::find()
                .order_by_asc(entities::session_wakeup::Column::SessionId)
                .all(&db)
                .await?;
            let sessions: BTreeSet<String> =
                models.into_iter().map(|model| model.session_id).collect();
            Ok(sessions.into_iter().collect())
        })
    }
}
