//! SQLite 会话事件日志仓储：日志追加辅助、`derive_messages` 投影、校验与重建。

use oc_protocol::MessageNode;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};
use serde_json::Value;

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, SessionLogRepository};
use crate::domain::session_log::{
    HEAD_MESSAGE_ID_KEY, KIND_HEAD_CHANGED, KIND_MESSAGE_APPENDED, SessionLogEntry, derive_messages,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, now_ms};
use super::message_chain::{active_head_id, chain_models};

/// 追加 `message_appended` 日志（调用方必须在同一事务内已写入消息投影）。
pub(crate) async fn append_message_log<C: ConnectionTrait>(
    connection: &C,
    message: &MessageNode,
    created_at_ms: u64,
) -> Result<(), StoreError> {
    let payload = serde_json::to_value(message)?;
    append_entry(
        connection,
        &message.session_id,
        KIND_MESSAGE_APPENDED,
        &payload,
        created_at_ms,
    )
    .await
}

/// 追加 `head_changed` 日志（活动时间线头切换/检查点恢复）。
pub(crate) async fn append_head_log<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    head_message_id: Option<&str>,
    created_at_ms: u64,
) -> Result<(), StoreError> {
    let payload = serde_json::json!({ HEAD_MESSAGE_ID_KEY: head_message_id });
    append_entry(
        connection,
        session_id,
        KIND_HEAD_CHANGED,
        &payload,
        created_at_ms,
    )
    .await
}

async fn append_entry<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    kind: &str,
    payload: &Value,
    created_at_ms: u64,
) -> Result<(), StoreError> {
    let latest = entities::session_log::Entity::find()
        .filter(entities::session_log::Column::SessionId.eq(session_id))
        .order_by_desc(entities::session_log::Column::Seq)
        .one(connection)
        .await?;
    let next_seq = latest
        .map(|model| model.seq)
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| StoreError::InvalidData("会话日志序号溢出".to_owned()))?;
    entities::session_log::ActiveModel {
        session_id: ActiveValue::Set(session_id.to_owned()),
        seq: ActiveValue::Set(next_seq),
        kind: ActiveValue::Set(kind.to_owned()),
        payload_json: ActiveValue::Set(serde_json::to_string(payload)?),
        created_at_ms: ActiveValue::Set(mappers::to_i64(created_at_ms)),
    }
    .insert(connection)
    .await?;
    Ok(())
}

async fn load_entries<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Vec<SessionLogEntry>, StoreError> {
    let models = entities::session_log::Entity::find()
        .filter(entities::session_log::Column::SessionId.eq(session_id))
        .order_by_asc(entities::session_log::Column::Seq)
        .all(connection)
        .await?;
    models
        .into_iter()
        .map(mappers::session_log_to_domain)
        .collect()
}

/// SQLite 会话事件日志仓储实现。
#[derive(Clone)]
pub struct SqliteSessionLogRepository {
    db: SqliteConn,
}

impl SqliteSessionLogRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SessionLogRepository for SqliteSessionLogRepository {
    fn list_entries(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<SessionLogEntry>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            load_entries(&db, &session_id).await
        })
    }

    fn derive_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let entries = load_entries(&db, &session_id).await?;
            derive_messages(&session_id, &entries)
        })
    }

    fn verify_projection(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            ensure_session_exists(&db, &session_id).await?;
            let entries = load_entries(&db, &session_id).await?;
            let derived = derive_messages(&session_id, &entries)?;
            let head = active_head_id(&db, &session_id).await?;
            let models = chain_models(&db, &session_id, head.as_deref()).await?;
            let projected = models
                .into_iter()
                .map(mappers::message_to_domain)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(derived == projected)
        })
    }

    fn rebuild_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let entries = load_entries(&tx, &session_id).await?;
            let derived = derive_messages(&session_id, &entries)?;
            entities::message::Entity::delete_many()
                .filter(entities::message::Column::SessionId.eq(&session_id))
                .exec(&tx)
                .await?;
            for message in &derived {
                mappers::message_to_active_model(message)?
                    .insert(&tx)
                    .await?;
            }
            let head = derived.last().map(|message| message.id.clone());
            let existing = entities::session_timeline::Entity::find_by_id(session_id.clone())
                .one(&tx)
                .await?;
            match existing {
                Some(model) => {
                    let mut active: entities::session_timeline::ActiveModel = model.into();
                    active.head_message_id = ActiveValue::Set(head);
                    active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms()));
                    active.update(&tx).await?;
                }
                None => {
                    entities::session_timeline::ActiveModel {
                        session_id: ActiveValue::Set(session_id.clone()),
                        head_message_id: ActiveValue::Set(head),
                        updated_at_ms: ActiveValue::Set(mappers::to_i64(now_ms())),
                    }
                    .insert(&tx)
                    .await?;
                }
            }
            tx.commit().await?;
            Ok(derived)
        })
    }
}
