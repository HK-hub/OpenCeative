//! SQLite 消息仓储实现。

use oc_protocol::MessageNode;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::{MessageRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, new_id, now_ms, rowid};

/// SQLite 消息仓储实现。
#[derive(Clone)]
pub struct SqliteMessageRepository {
    db: SqliteConn,
}

impl SqliteMessageRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl MessageRepository for SqliteMessageRepository {
    fn append_message(
        &self,
        draft: MessageDraft,
    ) -> RepoFuture<'_, Result<MessageNode, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &draft.session_id).await?;
            let parent_id = entities::message::Entity::find()
                .filter(entities::message::Column::SessionId.eq(&draft.session_id))
                .order_by_desc(rowid())
                .one(&tx)
                .await?
                .map(|message| message.id);
            let now = now_ms();
            let message = MessageNode {
                id: new_id(),
                session_id: draft.session_id.clone(),
                parent_id: parent_id.clone(),
                role: draft.role,
                content: draft.content.clone(),
                attachments: draft.attachments.clone(),
                reasoning: draft.reasoning.clone(),
                tool_calls: draft.tool_calls.clone(),
                tool_call_id: draft.tool_call_id.clone(),
                created_at_ms: now,
            };
            entities::message::ActiveModel {
                id: ActiveValue::Set(message.id.clone()),
                session_id: ActiveValue::Set(draft.session_id),
                parent_id: ActiveValue::Set(parent_id),
                role: ActiveValue::Set(mappers::message_role_to_str(draft.role).to_owned()),
                content_json: ActiveValue::Set(serde_json::to_string(&draft.content)?),
                attachments_json: ActiveValue::Set(serde_json::to_string(&draft.attachments)?),
                created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
                tool_calls_json: ActiveValue::Set(serde_json::to_string(&draft.tool_calls)?),
                reasoning_json: ActiveValue::Set(serde_json::to_string(&draft.reasoning)?),
                tool_call_id: ActiveValue::Set(draft.tool_call_id),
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
