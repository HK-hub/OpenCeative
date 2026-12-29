//! SQLite 模型调用账单仓储实现。

use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::domain::error::StoreError;
use crate::domain::models::{CostQuery, ModelCallRecord};
use crate::domain::repositories::{ModelCallRepository, RepoFuture};
use crate::harness::provider::{CostSummary, aggregate_records};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, rowid};

/// SQLite 模型账单仓储实现。
#[derive(Clone)]
pub struct SqliteModelCallRepository {
    db: SqliteConn,
}

impl SqliteModelCallRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl ModelCallRepository for SqliteModelCallRepository {
    fn record(&self, record: ModelCallRecord) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            ensure_session_exists(&db, &record.session_id).await?;
            mappers::model_call_to_model(record).insert(&db).await?;
            Ok(())
        })
    }

    fn summary(&self, query: CostQuery) -> RepoFuture<'_, Result<CostSummary, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let mut select = entities::model_call::Entity::find();
            if let Some(project_id) = query.project_id {
                select = select.filter(entities::model_call::Column::ProjectId.eq(project_id));
            }
            if let Some(session_id) = query.session_id {
                select = select.filter(entities::model_call::Column::SessionId.eq(session_id));
            }
            if let Some(model) = query.model {
                select = select.filter(entities::model_call::Column::Model.eq(model));
            }
            if let Some(from_ms) = query.from_ms {
                select = select.filter(
                    entities::model_call::Column::CreatedAtMs.gte(mappers::to_i64(from_ms)),
                );
            }
            if let Some(to_ms) = query.to_ms {
                select = select
                    .filter(entities::model_call::Column::CreatedAtMs.lt(mappers::to_i64(to_ms)));
            }
            let models = select.all(&db).await?;
            let records = models
                .into_iter()
                .map(mappers::model_call_to_domain)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(aggregate_records(records.iter()))
        })
    }

    fn list_by_session(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<ModelCallRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let models = entities::model_call::Entity::find()
                .filter(entities::model_call::Column::SessionId.eq(&session_id))
                .order_by_asc(entities::model_call::Column::CreatedAtMs)
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::model_call_to_domain)
                .collect()
        })
    }
}
