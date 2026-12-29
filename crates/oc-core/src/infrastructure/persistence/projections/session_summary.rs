//! SQLite SessionSummary 投影适配器：增量应用与从事件日志重建。

use oc_protocol::{Event, SessionSummary};
use sea_orm::{EntityTrait, QueryOrder, TransactionTrait};

use crate::domain::error::StoreError;
use crate::domain::projection::session_summary::{
    ProjectionRebuildReport, SESSION_SUMMARY_PROJECTION, SESSION_SUMMARY_SCHEMA_VERSION,
};
use crate::domain::repositories::{Projection, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::repositories::session_summary::store;

/// 基于 SQLite 的会话摘要投影。
#[derive(Clone)]
pub(crate) struct SqliteSessionSummaryProjection {
    db: SqliteConn,
}

impl SqliteSessionSummaryProjection {
    /// 使用共享连接句柄创建投影。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl Projection for SqliteSessionSummaryProjection {
    fn name(&self) -> &'static str {
        SESSION_SUMMARY_PROJECTION
    }

    fn schema_version(&self) -> u32 {
        SESSION_SUMMARY_SCHEMA_VERSION
    }

    fn apply(&self, event: &Event) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let event = event.clone();
        Box::pin(async move {
            let transaction = db.begin().await?;
            store::apply_strict_in_connection(&transaction, &event).await?;
            transaction.commit().await?;
            Ok(())
        })
    }

    fn rebuild_session(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<SessionSummary>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let transaction = db.begin().await?;
            let summary = store::rebuild_in_connection(&transaction, &session_id).await?;
            transaction.commit().await?;
            Ok(summary)
        })
    }

    fn rebuild_all(&self) -> RepoFuture<'_, Result<ProjectionRebuildReport, StoreError>> {
        Box::pin(async move {
            let sessions = entities::session::Entity::find()
                .order_by_asc(entities::session::Column::CreatedAtMs)
                .order_by_asc(entities::session::Column::Id)
                .all(&self.db)
                .await?;
            let mut report = ProjectionRebuildReport::default();
            for session in sessions {
                if let Some(summary) = self.rebuild_session(&session.id).await? {
                    report.add_session(&summary);
                }
            }
            Ok(report)
        })
    }
}
