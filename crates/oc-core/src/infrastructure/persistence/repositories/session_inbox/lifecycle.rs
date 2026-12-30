//! Inbox 投递生命周期：立即发送、投递确认与批次选择。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{InboxDelivery, InboxItem, InboxPriority, InboxStatus};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::helpers::ensure_session_exists;
use super::SqliteSessionInboxRepository;
use super::helpers::{find_pending, load_pending_models};

impl SqliteSessionInboxRepository {
    pub(super) async fn send_now_item(
        &self,
        session_id: &str,
        item_id: &str,
        now_ms: u64,
    ) -> Result<Option<InboxItem>, StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, session_id).await?;
        let pending = load_pending_models(&tx, session_id).await?;
        let Some(target) = pending.iter().find(|model| model.id == item_id).cloned() else {
            return Ok(None);
        };
        let mut ordered = vec![target];
        ordered.extend(pending.into_iter().filter(|model| model.id != item_id));
        let mut result = None;
        for (index, model) in ordered.into_iter().enumerate() {
            let is_target = model.id == item_id;
            let mut active: entities::session_inbox::ActiveModel = model.into();
            active.position = ActiveValue::Set(index as i64);
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
            if is_target {
                active.priority = ActiveValue::Set(InboxPriority::Immediate.as_str().to_owned());
            }
            let updated = active.update(&tx).await?;
            if is_target {
                result = Some(mappers::inbox_to_domain(updated)?);
            }
        }
        tx.commit().await?;
        Ok(result)
    }

    pub(super) async fn mark_item_delivered(
        &self,
        session_id: &str,
        item_id: &str,
        message_id: &str,
        turn_id: &str,
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, session_id).await?;
        let Some(model) = find_pending(&tx, session_id, item_id).await? else {
            return Ok(false);
        };
        let mut active: entities::session_inbox::ActiveModel = model.into();
        active.status = ActiveValue::Set(InboxStatus::Delivered.as_str().to_owned());
        active.delivered_message_id = ActiveValue::Set(Some(message_id.to_owned()));
        active.delivered_turn_id = ActiveValue::Set(Some(turn_id.to_owned()));
        active.delivered_at_ms = ActiveValue::Set(Some(mappers::to_i64(now_ms)));
        active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
        active.update(&tx).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub(super) async fn boundary_steers(
        &self,
        session_id: &str,
    ) -> Result<Vec<InboxItem>, StoreError> {
        let models = entities::session_inbox::Entity::find()
            .filter(entities::session_inbox::Column::SessionId.eq(session_id))
            .filter(entities::session_inbox::Column::Status.eq(InboxStatus::Pending.as_str()))
            .filter(entities::session_inbox::Column::Delivery.eq(InboxDelivery::Steer.as_str()))
            .filter(entities::session_inbox::Column::Priority.eq(InboxPriority::Normal.as_str()))
            .order_by_asc(entities::session_inbox::Column::Position)
            .order_by_asc(entities::session_inbox::Column::Seq)
            .all(&self.db)
            .await?;
        models.into_iter().map(mappers::inbox_to_domain).collect()
    }

    pub(super) async fn idle_batch(&self, session_id: &str) -> Result<Vec<InboxItem>, StoreError> {
        let pending = load_pending_models(&self.db, session_id).await?;
        if pending.is_empty() {
            return Ok(Vec::new());
        }
        let immediate: Vec<_> = pending
            .iter()
            .filter(|model| model.priority == InboxPriority::Immediate.as_str())
            .cloned()
            .collect();
        let selected = if !immediate.is_empty() {
            immediate
        } else if pending
            .iter()
            .any(|model| model.delivery == InboxDelivery::Steer.as_str())
        {
            pending
                .iter()
                .filter(|model| model.delivery == InboxDelivery::Steer.as_str())
                .cloned()
                .collect()
        } else {
            pending.into_iter().take(1).collect()
        };
        selected.into_iter().map(mappers::inbox_to_domain).collect()
    }
}
