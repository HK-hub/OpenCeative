//! Inbox 状态查询、暂停状态与终态清理。

use std::collections::HashSet;

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{InboxPause, InboxPauseReason, InboxPriority, InboxStatus};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::helpers::{ensure_session_exists, rowid};
use super::SqliteSessionInboxRepository;

impl SqliteSessionInboxRepository {
    pub(super) async fn pending_count(&self, session_id: &str) -> Result<u64, StoreError> {
        let count = entities::session_inbox::Entity::find()
            .filter(entities::session_inbox::Column::SessionId.eq(session_id))
            .filter(entities::session_inbox::Column::Status.eq(InboxStatus::Pending.as_str()))
            .count(&self.db)
            .await?;
        Ok(count)
    }

    pub(super) async fn has_immediate(&self, session_id: &str) -> Result<bool, StoreError> {
        let count = entities::session_inbox::Entity::find()
            .filter(entities::session_inbox::Column::SessionId.eq(session_id))
            .filter(entities::session_inbox::Column::Status.eq(InboxStatus::Pending.as_str()))
            .filter(entities::session_inbox::Column::Priority.eq(InboxPriority::Immediate.as_str()))
            .count(&self.db)
            .await?;
        Ok(count > 0)
    }

    pub(super) async fn pending_session_ids(&self) -> Result<Vec<String>, StoreError> {
        let models = entities::session_inbox::Entity::find()
            .filter(entities::session_inbox::Column::Status.eq(InboxStatus::Pending.as_str()))
            .all(&self.db)
            .await?;
        let mut sessions: Vec<String> = models
            .into_iter()
            .map(|model| model.session_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        sessions.sort();
        Ok(sessions)
    }

    pub(super) async fn load_inbox_state(
        &self,
        session_id: &str,
    ) -> Result<Option<InboxPause>, StoreError> {
        let model = entities::session_inbox_state::Entity::find_by_id(session_id.to_owned())
            .one(&self.db)
            .await?;
        match model {
            Some(model) => mappers::inbox_pause_to_domain(model),
            None => Ok(None),
        }
    }

    pub(super) async fn pause_state(
        &self,
        session_id: &str,
        reason: InboxPauseReason,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let tx = self.db.begin().await?;
        ensure_session_exists(&tx, session_id).await?;
        let existing = entities::session_inbox_state::Entity::find_by_id(session_id.to_owned())
            .one(&tx)
            .await?;
        match existing {
            Some(model) => {
                let mut active: entities::session_inbox_state::ActiveModel = model.into();
                active.paused_reason = ActiveValue::Set(Some(reason.as_str().to_owned()));
                active.paused_at_ms = ActiveValue::Set(Some(mappers::to_i64(now_ms)));
                active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
                active.update(&tx).await?;
            }
            None => {
                entities::session_inbox_state::ActiveModel {
                    session_id: ActiveValue::Set(session_id.to_owned()),
                    paused_reason: ActiveValue::Set(Some(reason.as_str().to_owned())),
                    paused_at_ms: ActiveValue::Set(Some(mappers::to_i64(now_ms))),
                    updated_at_ms: ActiveValue::Set(mappers::to_i64(now_ms)),
                }
                .insert(&tx)
                .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn clear_pause_state(
        &self,
        session_id: &str,
        _now_ms: u64,
    ) -> Result<(), StoreError> {
        let tx = self.db.begin().await?;
        entities::session_inbox_state::Entity::delete_many()
            .filter(entities::session_inbox_state::Column::SessionId.eq(session_id))
            .exec(&tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn prune_terminal_items(
        &self,
        session_id: &str,
        keep: usize,
    ) -> Result<(), StoreError> {
        let tx = self.db.begin().await?;
        let models = entities::session_inbox::Entity::find()
            .filter(entities::session_inbox::Column::SessionId.eq(session_id))
            .filter(entities::session_inbox::Column::Status.is_in([
                InboxStatus::Delivered.as_str(),
                InboxStatus::Cancelled.as_str(),
            ]))
            .order_by_desc(entities::session_inbox::Column::UpdatedAtMs)
            .order_by_desc(rowid())
            .all(&tx)
            .await?;
        for model in models.into_iter().skip(keep) {
            entities::session_inbox::Entity::delete_by_id(model.id)
                .exec(&tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
