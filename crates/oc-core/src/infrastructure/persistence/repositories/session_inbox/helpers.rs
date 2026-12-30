//! Inbox 仓储共享查询辅助。

use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::domain::error::StoreError;
use crate::domain::repositories::{InboxItem, InboxStatus};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

pub(super) async fn load_pending_models<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Vec<entities::session_inbox::Model>, StoreError> {
    Ok(entities::session_inbox::Entity::find()
        .filter(entities::session_inbox::Column::SessionId.eq(session_id))
        .filter(entities::session_inbox::Column::Status.eq(InboxStatus::Pending.as_str()))
        .order_by_asc(entities::session_inbox::Column::Position)
        .order_by_asc(entities::session_inbox::Column::Seq)
        .all(connection)
        .await?)
}

pub(super) async fn load_pending<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Vec<InboxItem>, StoreError> {
    load_pending_models(connection, session_id)
        .await?
        .into_iter()
        .map(mappers::inbox_to_domain)
        .collect()
}

pub(super) async fn find_pending<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    item_id: &str,
) -> Result<Option<entities::session_inbox::Model>, StoreError> {
    Ok(entities::session_inbox::Entity::find()
        .filter(entities::session_inbox::Column::SessionId.eq(session_id))
        .filter(entities::session_inbox::Column::Id.eq(item_id))
        .filter(entities::session_inbox::Column::Status.eq(InboxStatus::Pending.as_str()))
        .one(connection)
        .await?)
}

pub(super) async fn next_seq<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<u64, StoreError> {
    let latest = entities::session_inbox::Entity::find()
        .filter(entities::session_inbox::Column::SessionId.eq(session_id))
        .order_by_desc(entities::session_inbox::Column::Seq)
        .one(connection)
        .await?;
    Ok(latest
        .map(|model| mappers::to_u64(model.seq).saturating_add(1))
        .unwrap_or(1))
}
