//! SQLite 消息仓储实现。

use oc_protocol::{MessageNode, MessageRole, ToolCallSpec};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{MessageRepository, RepoFuture};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, new_id, now_ms, rowid};

/// SQLite 消息仓储实现。
#[derive(Clone)]
pub struct SqliteMessageRepository {
    db: DatabaseConnection,
}

impl SqliteMessageRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl MessageRepository for SqliteMessageRepository {
    fn append_message(
        &self,
        session_id: &str,
        role: MessageRole,
        content: String,
        tool_calls: Vec<ToolCallSpec>,
        tool_call_id: Option<String>,
    ) -> RepoFuture<'_, Result<MessageNode, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let parent_id = entities::message::Entity::find()
                .filter(entities::message::Column::SessionId.eq(&session_id))
                .order_by_desc(rowid())
                .one(&tx)
                .await?
                .map(|message| message.id);
            let now = now_ms();
            let message = MessageNode {
                id: new_id(),
                session_id: session_id.clone(),
                parent_id: parent_id.clone(),
                role,
                content: content.clone(),
                tool_calls: tool_calls.clone(),
                tool_call_id: tool_call_id.clone(),
                created_at_ms: now,
            };
            entities::message::ActiveModel {
                id: ActiveValue::Set(message.id.clone()),
                session_id: ActiveValue::Set(session_id),
                parent_id: ActiveValue::Set(parent_id),
                role: ActiveValue::Set(mappers::message_role_to_str(role).to_owned()),
                content_json: ActiveValue::Set(serde_json::to_string(&content)?),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
                tool_calls_json: ActiveValue::Set(serde_json::to_string(&tool_calls)?),
                tool_call_id: ActiveValue::Set(tool_call_id),
            }
            .insert(&tx)
            .await?;
            tx.commit().await?;
            Ok(message)
        })
    }

    fn list_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let models = entities::message::Entity::find()
                .filter(entities::message::Column::SessionId.eq(&session_id))
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models.into_iter().map(mappers::message_to_domain).collect()
        })
    }
}
