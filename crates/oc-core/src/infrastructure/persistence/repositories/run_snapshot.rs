//! SQLite 运行快照仓储实现。

use sea_orm::{ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::domain::error::StoreError;
use crate::domain::models::{RUN_SNAPSHOT_VERSION, RunSnapshot};
use crate::domain::repositories::{RepoFuture, RunSnapshotRepository};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::rowid;

/// SQLite 运行快照仓储实现。
#[derive(Clone)]
pub struct SqliteRunSnapshotRepository {
    db: SqliteConn,
}

impl SqliteRunSnapshotRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl RunSnapshotRepository for SqliteRunSnapshotRepository {
    fn save(&self, snapshot: RunSnapshot) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            if snapshot.version != RUN_SNAPSHOT_VERSION {
                return Err(StoreError::UnsupportedSnapshotVersion {
                    found: snapshot.version,
                    supported: RUN_SNAPSHOT_VERSION,
                });
            }
            let existing = entities::run_snapshot::Entity::find_by_id(&snapshot.run_id)
                .one(&db)
                .await?;
            match existing {
                Some(model) => {
                    let created_at_ms = model.created_at_ms;
                    let mut active = mappers::run_snapshot_to_model(snapshot, Some(created_at_ms))?;
                    active.run_id = ActiveValue::Unchanged(model.run_id);
                    active.update(&db).await?;
                }
                None => {
                    mappers::run_snapshot_to_model(snapshot, None)?
                        .insert(&db)
                        .await?;
                }
            }
            Ok(())
        })
    }

    fn load(&self, run_id: &str) -> RepoFuture<'_, Result<Option<RunSnapshot>, StoreError>> {
        let db = self.db.clone();
        let run_id = run_id.to_owned();
        Box::pin(async move {
            let model = entities::run_snapshot::Entity::find_by_id(&run_id)
                .one(&db)
                .await?;
            model.map(mappers::run_snapshot_to_domain).transpose()
        })
    }

    fn list_incomplete(&self) -> RepoFuture<'_, Result<Vec<RunSnapshot>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::run_snapshot::Entity::find()
                .filter(entities::run_snapshot::Column::Completed.eq(false))
                .order_by_asc(entities::run_snapshot::Column::UpdatedAtMs)
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::run_snapshot_to_domain)
                .collect()
        })
    }
}
