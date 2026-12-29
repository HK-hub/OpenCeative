//! SQLite 项目仓储实现。

use oc_protocol::Project;
use sea_orm::{ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::domain::error::StoreError;
use crate::domain::repositories::{ProjectRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{new_id, now_ms};

/// SQLite 项目仓储实现。
#[derive(Clone)]
pub struct SqliteProjectRepository {
    db: SqliteConn,
}

impl SqliteProjectRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl ProjectRepository for SqliteProjectRepository {
    fn add_project(
        &self,
        path: String,
        name: String,
    ) -> RepoFuture<'_, Result<Project, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let canonical = std::fs::canonicalize(&path)
                .map_err(|_| StoreError::ProjectPathNotFound(path.clone()))?;
            if !canonical.is_dir() {
                return Err(StoreError::ProjectPathNotDirectory(path));
            }
            let canonical_path = canonical.to_string_lossy().into_owned();
            if let Some(existing) = entities::project::Entity::find()
                .filter(entities::project::Column::Path.eq(&canonical_path))
                .one(&db)
                .await?
            {
                return Ok(mappers::project_to_domain(existing));
            }
            let active = entities::project::ActiveModel {
                id: ActiveValue::Set(new_id()),
                path: ActiveValue::Set(canonical_path),
                name: ActiveValue::Set(name),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms())),
            };
            let model = active.insert(&db).await?;
            Ok(mappers::project_to_domain(model))
        })
    }

    fn list_projects(&self) -> RepoFuture<'_, Result<Vec<Project>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::project::Entity::find()
                .order_by_asc(entities::project::Column::CreatedAtMs)
                .order_by_asc(entities::project::Column::Id)
                .all(&db)
                .await?;
            Ok(models.into_iter().map(mappers::project_to_domain).collect())
        })
    }
}
