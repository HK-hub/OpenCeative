//! SQLite 会话待办仓储：事务内整体替换清单并追加 `TodoUpdated` 事件。

use oc_protocol::{EventKind, TodoItem, TodoStatus};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, SessionTodoRepository};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;

use super::helpers::{append_event_in_connection, ensure_session_exists, now_ms};

/// SQLite 会话待办仓储实现。
#[derive(Clone)]
pub struct SqliteSessionTodoRepository {
    db: SqliteConn,
}

impl SqliteSessionTodoRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SessionTodoRepository for SqliteSessionTodoRepository {
    fn replace(
        &self,
        session_id: &str,
        items: Vec<TodoItem>,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            entities::session_todo::Entity::delete_many()
                .filter(entities::session_todo::Column::SessionId.eq(&session_id))
                .exec(&tx)
                .await?;
            let now = now_ms();
            for (position, item) in items.iter().enumerate() {
                let position = i32::try_from(position)
                    .map_err(|_| StoreError::InvalidData("待办事项数量超过上限".to_owned()))?;
                entities::session_todo::ActiveModel {
                    session_id: ActiveValue::Set(session_id.clone()),
                    position: ActiveValue::Set(position),
                    content: ActiveValue::Set(item.content.clone()),
                    status: ActiveValue::Set(item.status.as_str().to_owned()),
                    active_form: ActiveValue::Set(item.active_form.clone()),
                    updated_at_ms: ActiveValue::Set(i64::try_from(now).unwrap_or(i64::MAX)),
                }
                .insert(&tx)
                .await?;
            }
            let payload = json!({ event_payload::ITEMS: items });
            append_event_in_connection(&tx, &session_id, EventKind::TodoUpdated, payload, now)
                .await?;
            tx.commit().await?;
            Ok(())
        })
    }

    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<TodoItem>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let rows = entities::session_todo::Entity::find()
                .filter(entities::session_todo::Column::SessionId.eq(&session_id))
                .order_by_asc(entities::session_todo::Column::Position)
                .all(&db)
                .await?;
            rows.into_iter()
                .map(|row| {
                    let status = TodoStatus::parse(&row.status).ok_or_else(|| {
                        StoreError::InvalidData(format!("未知待办状态：{}", row.status))
                    })?;
                    Ok(TodoItem {
                        content: row.content,
                        status,
                        active_form: row.active_form,
                    })
                })
                .collect()
        })
    }
}
