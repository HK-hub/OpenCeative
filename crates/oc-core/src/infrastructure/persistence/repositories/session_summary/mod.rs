//! SQLite 会话摘要检查点仓储实现。

pub(crate) mod store;

use sea_orm::{EntityTrait, QueryOrder};

use crate::domain::error::StoreError;
use crate::domain::projection::session_summary::SessionSummaryRecord;
use crate::domain::repositories::{RepoFuture, SessionSummaryRepository};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

/// SQLite 会话摘要检查点仓储。
#[derive(Clone)]
pub struct SqliteSessionSummaryRepository {
    db: SqliteConn,
}

impl SqliteSessionSummaryRepository {
    /// 使用共享连接句柄创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SessionSummaryRepository for SqliteSessionSummaryRepository {
    fn get(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<SessionSummaryRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move { store::load_record(&db, &session_id).await })
    }

    fn list(&self) -> RepoFuture<'_, Result<Vec<SessionSummaryRecord>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::session_summary::Entity::find()
                .order_by_desc(entities::session_summary::Column::UpdatedAtMs)
                .order_by_asc(entities::session_summary::Column::SessionId)
                .all(&db)
                .await?;
            Ok(models
                .into_iter()
                .map(mappers::session_summary_to_record)
                .collect())
        })
    }

    fn save(&self, record: SessionSummaryRecord) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(
            async move { store::upsert_summary(&db, record.schema_version, &record.summary).await },
        )
    }

    fn delete(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move { store::delete_summary(&db, &session_id).await })
    }
}
