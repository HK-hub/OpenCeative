//! SQLite 工具输出溢出仓储实现。

use sea_orm::{ActiveModelTrait, ActiveValue, EntityTrait};

use crate::domain::error::StoreError;
use crate::domain::models::SpillRef;
use crate::domain::repositories::{RepoFuture, SpillRepository};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{new_id, now_ms};

/// SQLite 溢出内容仓储实现。
#[derive(Clone)]
pub struct SqliteSpillRepository {
    db: SqliteConn,
}

impl SqliteSpillRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SpillRepository for SqliteSpillRepository {
    fn save(
        &self,
        session_id: Option<&str>,
        tool_name: &str,
        content: String,
    ) -> RepoFuture<'_, Result<SpillRef, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.map(str::to_owned);
        let tool_name = tool_name.to_owned();
        Box::pin(async move {
            let id = new_id();
            let chars = content.chars().count();
            entities::spill::ActiveModel {
                id: ActiveValue::Set(id.clone()),
                session_id: ActiveValue::Set(session_id),
                tool_name: ActiveValue::Set(tool_name),
                content: ActiveValue::Set(content),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms())),
            }
            .insert(&db)
            .await?;
            Ok(SpillRef { id, chars })
        })
    }

    fn load(&self, id: &str) -> RepoFuture<'_, Result<Option<String>, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let model = entities::spill::Entity::find_by_id(&id).one(&db).await?;
            Ok(model.map(|model| model.content))
        })
    }
}
