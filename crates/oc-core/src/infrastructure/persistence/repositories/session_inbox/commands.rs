//! Inbox 仓储命令实现：入队、查询、编辑、取消、切换投递模式与重排。

use std::collections::{HashMap, HashSet};

use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    InboxDelivery, InboxEnqueue, InboxEnqueueOutcome, InboxItem, InboxStatus,
};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::helpers::{ensure_session_exists, new_id};
use super::helpers::{find_pending, load_pending, load_pending_models, next_seq};
use super::{PENDING_LIMIT_ERROR, SqliteSessionInboxRepository};

impl SqliteSessionInboxRepository {
    pub(super) async fn enqueue_command(
        &self,
        request: InboxEnqueue,
    ) -> Result<InboxEnqueueOutcome, StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, &request.session_id).await?;
        if let Some(item) = self.find_idempotent(&tx, &request).await? {
            tx.commit().await?;
            return Ok(InboxEnqueueOutcome {
                item,
                created: false,
            });
        }
        let pending = load_pending(&tx, &request.session_id).await?;
        ensure_capacity(&request, pending.len())?;
        let position = allocate_position(&tx, &request, &pending).await?;
        let seq = next_seq(&tx, &request.session_id).await?;
        let item = InboxItem {
            id: new_id(),
            session_id: request.session_id.clone(),
            seq,
            delivery: request.delivery,
            priority: request.priority,
            status: InboxStatus::Pending,
            position,
            content: request.content,
            attachments: request.attachments,
            client_request_id: request.client_request_id,
            created_at_ms: request.now_ms,
            updated_at_ms: request.now_ms,
            delivered_message_id: None,
            delivered_turn_id: None,
            delivered_at_ms: None,
            cancelled_at_ms: None,
        };
        let model = mappers::inbox_to_active_model(&item)?.insert(&tx).await?;
        tx.commit().await?;
        Ok(InboxEnqueueOutcome {
            item: mappers::inbox_to_domain(model)?,
            created: true,
        })
    }

    async fn find_idempotent(
        &self,
        connection: &impl ConnectionTrait,
        request: &InboxEnqueue,
    ) -> Result<Option<InboxItem>, StoreError> {
        let Some(client_request_id) = &request.client_request_id else {
            return Ok(None);
        };
        let model = entities::session_inbox::Entity::find()
            .filter(entities::session_inbox::Column::SessionId.eq(&request.session_id))
            .filter(entities::session_inbox::Column::ClientRequestId.eq(client_request_id))
            .one(connection)
            .await?;
        model.map(mappers::inbox_to_domain).transpose()
    }

    pub(super) async fn list_pending_items(
        &self,
        session_id: &str,
    ) -> Result<Vec<InboxItem>, StoreError> {
        ensure_session_exists(&self.db, session_id).await?;
        load_pending(&self.db, session_id).await
    }

    pub(super) async fn get_item(
        &self,
        session_id: &str,
        item_id: &str,
    ) -> Result<Option<InboxItem>, StoreError> {
        ensure_session_exists(&self.db, session_id).await?;
        let model = entities::session_inbox::Entity::find()
            .filter(entities::session_inbox::Column::SessionId.eq(session_id))
            .filter(entities::session_inbox::Column::Id.eq(item_id))
            .one(&self.db)
            .await?;
        model.map(mappers::inbox_to_domain).transpose()
    }

    pub(super) async fn edit_item(
        &self,
        session_id: &str,
        item_id: &str,
        content: String,
        attachments: Vec<oc_protocol::MessageAttachment>,
        now_ms: u64,
    ) -> Result<Option<InboxItem>, StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, session_id).await?;
        let Some(model) = find_pending(&tx, session_id, item_id).await? else {
            return Ok(None);
        };
        let mut active: entities::session_inbox::ActiveModel = model.into();
        active.content = ActiveValue::Set(content);
        active.attachments_json = ActiveValue::Set(serde_json::to_string(&attachments)?);
        active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
        let updated = active.update(&tx).await?;
        tx.commit().await?;
        Ok(Some(mappers::inbox_to_domain(updated)?))
    }

    pub(super) async fn cancel_item(
        &self,
        session_id: &str,
        item_id: &str,
        now_ms: u64,
    ) -> Result<Option<InboxItem>, StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, session_id).await?;
        let Some(model) = find_pending(&tx, session_id, item_id).await? else {
            return Ok(None);
        };
        let mut active: entities::session_inbox::ActiveModel = model.into();
        active.status = ActiveValue::Set(InboxStatus::Cancelled.as_str().to_owned());
        active.cancelled_at_ms = ActiveValue::Set(Some(mappers::to_i64(now_ms)));
        active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
        let updated = active.update(&tx).await?;
        tx.commit().await?;
        Ok(Some(mappers::inbox_to_domain(updated)?))
    }

    pub(super) async fn set_delivery_mode(
        &self,
        session_id: &str,
        item_id: &str,
        delivery: InboxDelivery,
        now_ms: u64,
    ) -> Result<Option<InboxItem>, StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, session_id).await?;
        let Some(model) = find_pending(&tx, session_id, item_id).await? else {
            return Ok(None);
        };
        let mut active: entities::session_inbox::ActiveModel = model.into();
        active.delivery = ActiveValue::Set(delivery.as_str().to_owned());
        active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
        let updated = active.update(&tx).await?;
        tx.commit().await?;
        Ok(Some(mappers::inbox_to_domain(updated)?))
    }

    pub(super) async fn reorder_items(
        &self,
        session_id: &str,
        item_ids: &[String],
        now_ms: u64,
    ) -> Result<Vec<InboxItem>, StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, session_id).await?;
        let pending = load_pending_models(&tx, session_id).await?;
        let pending_ids: HashSet<&str> = pending.iter().map(|model| model.id.as_str()).collect();
        let requested_ids: HashSet<&str> = item_ids.iter().map(String::as_str).collect();
        if requested_ids.len() != item_ids.len()
            || pending_ids.len() != item_ids.len()
            || requested_ids != pending_ids
        {
            return Err(StoreError::InvalidData(
                "reorder 必须完整包含当前全部 pending 消息".to_owned(),
            ));
        }
        let mut models: HashMap<&str, &entities::session_inbox::Model> = pending
            .iter()
            .map(|model| (model.id.as_str(), model))
            .collect();
        let mut result = Vec::with_capacity(item_ids.len());
        for (index, id) in item_ids.iter().enumerate() {
            let model = models
                .remove(id.as_str())
                .ok_or_else(|| StoreError::InvalidData("reorder 消息集合不一致".to_owned()))?;
            let mut active: entities::session_inbox::ActiveModel = model.clone().into();
            active.position = ActiveValue::Set(index as i64);
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
            let updated = active.update(&tx).await?;
            result.push(mappers::inbox_to_domain(updated)?);
        }
        tx.commit().await?;
        Ok(result)
    }
}

fn ensure_capacity(request: &InboxEnqueue, pending_len: usize) -> Result<(), StoreError> {
    if request
        .max_pending
        .is_some_and(|limit| pending_len >= limit)
    {
        return Err(StoreError::InvalidData(PENDING_LIMIT_ERROR.to_owned()));
    }
    Ok(())
}

async fn allocate_position(
    connection: &impl ConnectionTrait,
    request: &InboxEnqueue,
    pending: &[InboxItem],
) -> Result<i64, StoreError> {
    if !request.place_front {
        return Ok(pending
            .last()
            .map(|model| model.position.saturating_add(1))
            .unwrap_or(0));
    }
    if !pending.is_empty() {
        entities::session_inbox::Entity::update_many()
            .col_expr(
                entities::session_inbox::Column::Position,
                Expr::col(entities::session_inbox::Column::Position).add(1),
            )
            .filter(entities::session_inbox::Column::SessionId.eq(&request.session_id))
            .filter(entities::session_inbox::Column::Status.eq(InboxStatus::Pending.as_str()))
            .exec(connection)
            .await?;
    }
    Ok(0)
}
