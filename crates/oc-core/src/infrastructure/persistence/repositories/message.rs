//! SQLite 消息仓储实现：追加式消息与活动时间线头指针。

use oc_protocol::MessageNode;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::{MessageRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, new_id, now_ms, rowid};
use super::message_chain::{
    active_head_id, chain_ids, chain_models, is_ancestor_in_connection, timeline_head,
};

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

async fn latest_message_id(
    tx: &impl ConnectionTrait,
    session_id: &str,
) -> Result<Option<String>, StoreError> {
    Ok(entities::message::Entity::find()
        .filter(entities::message::Column::SessionId.eq(session_id))
        .order_by_desc(rowid())
        .one(tx)
        .await?
        .map(|message| message.id))
}

fn build_message_node(draft: &MessageDraft, parent_id: Option<String>, now: u64) -> MessageNode {
    MessageNode {
        id: new_id(),
        session_id: draft.session_id.clone(),
        parent_id,
        role: draft.role,
        content: draft.content.clone(),
        attachments: draft.attachments.clone(),
        reasoning: draft.reasoning.clone(),
        tool_calls: draft.tool_calls.clone(),
        tool_call_id: draft.tool_call_id.clone(),
        created_at_ms: now,
    }
}

fn build_active_model(
    draft: &MessageDraft,
    message: &MessageNode,
    now: u64,
) -> Result<entities::message::ActiveModel, StoreError> {
    Ok(entities::message::ActiveModel {
        id: ActiveValue::Set(message.id.clone()),
        session_id: ActiveValue::Set(draft.session_id.clone()),
        parent_id: ActiveValue::Set(message.parent_id.clone()),
        role: ActiveValue::Set(mappers::message_role_to_str(draft.role).to_owned()),
        content_json: ActiveValue::Set(serde_json::to_string(&draft.content)?),
        attachments_json: ActiveValue::Set(serde_json::to_string(&draft.attachments)?),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
        tool_calls_json: ActiveValue::Set(serde_json::to_string(&draft.tool_calls)?),
        reasoning_json: ActiveValue::Set(serde_json::to_string(&draft.reasoning)?),
        tool_call_id: ActiveValue::Set(draft.tool_call_id.clone()),
    })
}

async fn advance_timeline(
    tx: &impl ConnectionTrait,
    session_id: &str,
    message_id: &str,
    now: u64,
) -> Result<(), StoreError> {
    entities::session_timeline::ActiveModel {
        session_id: ActiveValue::Set(session_id.to_owned()),
        head_message_id: ActiveValue::Set(Some(message_id.to_owned())),
        updated_at_ms: ActiveValue::Set(mappers::to_i64(now)),
    }
    .update(tx)
    .await?;
    Ok(())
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
            let timeline = timeline_head(&tx, &draft.session_id).await?;
            let parent_id = match &timeline {
                Some(head) => head.clone(),
                None => latest_message_id(&tx, &draft.session_id).await?,
            };
            let now = now_ms();
            let message = build_message_node(&draft, parent_id, now);
            build_active_model(&draft, &message, now)?
                .insert(&tx)
                .await?;
            if timeline.is_some() {
                advance_timeline(&tx, &draft.session_id, &message.id, now).await?;
            }
            super::session_log::append_message_log(&tx, &message, now).await?;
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
            let head = active_head_id(&db, &session_id).await?;
            let models = chain_models(&db, &session_id, head.as_deref()).await?;
            models.into_iter().map(mappers::message_to_domain).collect()
        })
    }

    fn active_head_message_id(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<String>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            active_head_id(&db, &session_id).await
        })
    }

    fn set_active_head(
        &self,
        session_id: &str,
        head_message_id: Option<&str>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let head = head_message_id.map(str::to_owned);
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            if let Some(head_id) = &head {
                let exists = entities::message::Entity::find()
                    .filter(entities::message::Column::SessionId.eq(&session_id))
                    .filter(entities::message::Column::Id.eq(head_id))
                    .one(&tx)
                    .await?;
                if exists.is_none() {
                    return Err(StoreError::InvalidData(format!(
                        "活动头消息不属于会话：{head_id}"
                    )));
                }
            }
            let existing = entities::session_timeline::Entity::find_by_id(session_id.clone())
                .one(&tx)
                .await?;
            match existing {
                Some(model) => {
                    let mut active: entities::session_timeline::ActiveModel = model.into();
                    active.head_message_id = ActiveValue::Set(head.clone());
                    active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
                    active.update(&tx).await?;
                }
                None => {
                    entities::session_timeline::ActiveModel {
                        session_id: ActiveValue::Set(session_id.clone()),
                        head_message_id: ActiveValue::Set(head.clone()),
                        updated_at_ms: ActiveValue::Set(mappers::to_i64(now_ms)),
                    }
                    .insert(&tx)
                    .await?;
                }
            }
            super::session_log::append_head_log(&tx, &session_id, head.as_deref(), now_ms).await?;
            tx.commit().await?;
            Ok(())
        })
    }

    fn ancestor_chain_ids(
        &self,
        session_id: &str,
        head_message_id: Option<&str>,
    ) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let head = head_message_id.map(str::to_owned);
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            chain_ids(&db, &session_id, head.as_deref()).await
        })
    }

    fn is_ancestor(
        &self,
        session_id: &str,
        ancestor_id: &str,
        descendant_id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let ancestor = ancestor_id.to_owned();
        let descendant = descendant_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            is_ancestor_in_connection(&db, &session_id, &ancestor, &descendant).await
        })
    }
}
