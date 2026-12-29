//! 仓储共享辅助：时间、ID、会话存在性检查与同事务事件追加。

use oc_protocol::{Event, EventKind};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter,
    QueryOrder,
};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::error::StoreError;
use crate::harness::clock::{Clock, SystemClock};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

pub(super) fn now_ms() -> u64 {
    SystemClock.now_ms()
}

pub(super) fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub(super) fn rowid() -> Expr {
    Expr::cust("rowid")
}

pub(super) async fn load_session<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<entities::session::Model, StoreError> {
    entities::session::Entity::find_by_id(session_id)
        .one(connection)
        .await?
        .ok_or_else(|| StoreError::SessionNotFound(session_id.to_owned()))
}

pub(super) async fn ensure_session_exists<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<(), StoreError> {
    load_session(connection, session_id).await.map(|_| ())
}

/// 在给定连接/事务内追加事件、同事务折叠会话摘要投影，并返回分配到的序号。
pub(crate) async fn append_event_in_connection<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    kind: EventKind,
    payload: Value,
    created_at_ms: u64,
) -> Result<u64, StoreError> {
    let last = entities::event::Entity::find()
        .filter(entities::event::Column::SessionId.eq(session_id))
        .order_by_desc(entities::event::Column::Seq)
        .one(connection)
        .await?;
    let next_seq = last.map_or(1, |model| mappers::to_u64(model.seq).saturating_add(1));
    let payload_json = serde_json::to_string(&payload)?;
    entities::event::ActiveModel {
        session_id: ActiveValue::Set(session_id.to_owned()),
        seq: ActiveValue::Set(mappers::to_i64(next_seq)),
        kind: ActiveValue::Set(mappers::event_kind_to_str(kind).to_owned()),
        payload_json: ActiveValue::Set(payload_json),
        created_at_ms: ActiveValue::Set(mappers::to_i64(created_at_ms)),
    }
    .insert(connection)
    .await?;
    let event = Event {
        seq: next_seq,
        session_id: session_id.to_owned(),
        kind,
        payload,
        created_at_ms,
    };
    super::session_summary::store::apply_event_in_connection(connection, &event).await?;
    Ok(next_seq)
}
