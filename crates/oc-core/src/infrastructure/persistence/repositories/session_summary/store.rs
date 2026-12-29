//! 会话摘要检查点的 SeaORM 读写、同事务折叠与重建重放。

use oc_protocol::{Event, SessionSummary};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};

use crate::domain::error::StoreError;
use crate::domain::projection::session_summary::{
    SESSION_SUMMARY_SCHEMA_VERSION, SessionSummaryRecord, apply_event, initial_summary,
};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

/// 重建重放时每页读取的事件数量。
pub(crate) const REBUILD_EVENT_PAGE_SIZE: u64 = 500;

/// 读取单个会话的摘要检查点。
pub(crate) async fn load_record<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Option<SessionSummaryRecord>, StoreError> {
    let model = entities::session_summary::Entity::find_by_id(session_id)
        .one(connection)
        .await?;
    Ok(model.map(mappers::session_summary_to_record))
}

/// 覆盖写入摘要检查点；不存在时插入，存在时按主键更新。
pub(crate) async fn upsert_summary<C: ConnectionTrait>(
    connection: &C,
    schema_version: u32,
    summary: &SessionSummary,
) -> Result<(), StoreError> {
    let exists = entities::session_summary::Entity::find_by_id(&summary.session_id)
        .one(connection)
        .await?
        .is_some();
    let active = mappers::session_summary_to_active_model(schema_version, summary);
    if exists {
        active.update(connection).await?;
    } else {
        active.insert(connection).await?;
    }
    Ok(())
}

/// 删除会话摘要检查点；返回是否存在。
pub(crate) async fn delete_summary<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<bool, StoreError> {
    let result = entities::session_summary::Entity::delete_many()
        .filter(entities::session_summary::Column::SessionId.eq(session_id))
        .exec(connection)
        .await?;
    Ok(result.rows_affected > 0)
}

/// 在事件写入的同一连接内折叠摘要投影；缺号时按会话全部事件重建自愈。
pub(crate) async fn apply_event_in_connection<C: ConnectionTrait>(
    connection: &C,
    event: &Event,
) -> Result<(), StoreError> {
    match apply_strict_in_connection(connection, event).await {
        Err(StoreError::ProjectionSequence { .. }) => {
            rebuild_and_discard(connection, &event.session_id).await
        }
        other => other,
    }
}

/// 严格增量应用：检查点缺失或版本过期时重建；事件缺号返回
/// [`StoreError::ProjectionSequence`] 由调用方决定是否重建。
pub(crate) async fn apply_strict_in_connection<C: ConnectionTrait>(
    connection: &C,
    event: &Event,
) -> Result<(), StoreError> {
    let record = load_record(connection, &event.session_id).await?;
    let Some(record) = record else {
        return rebuild_and_discard(connection, &event.session_id).await;
    };
    if record.schema_version != SESSION_SUMMARY_SCHEMA_VERSION {
        return rebuild_and_discard(connection, &event.session_id).await;
    }
    let mut summary = record.summary;
    apply_event(&mut summary, event)?;
    upsert_summary(connection, SESSION_SUMMARY_SCHEMA_VERSION, &summary).await
}

async fn rebuild_and_discard<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<(), StoreError> {
    rebuild_in_connection(connection, session_id)
        .await
        .map(|_| ())
}

/// 从事件日志重建单个会话摘要并覆盖检查点；会话不存在或无事件时返回 `None`。
pub(crate) async fn rebuild_in_connection<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Option<SessionSummary>, StoreError> {
    let exists = entities::session::Entity::find_by_id(session_id)
        .one(connection)
        .await?
        .is_some();
    if !exists {
        delete_summary(connection, session_id).await?;
        return Ok(None);
    }
    let Some(summary) = replay_session(connection, session_id).await? else {
        delete_summary(connection, session_id).await?;
        return Ok(None);
    };
    upsert_summary(connection, SESSION_SUMMARY_SCHEMA_VERSION, &summary).await?;
    Ok(Some(summary))
}

async fn replay_session<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Option<SessionSummary>, StoreError> {
    let mut summary = initial_summary(session_id);
    let mut after_seq = 0_u64;
    loop {
        let models = entities::event::Entity::find()
            .filter(entities::event::Column::SessionId.eq(session_id))
            .filter(entities::event::Column::Seq.gt(mappers::to_i64(after_seq)))
            .order_by_asc(entities::event::Column::Seq)
            .limit(REBUILD_EVENT_PAGE_SIZE)
            .all(connection)
            .await?;
        if models.is_empty() {
            break;
        }
        let page_len = models.len() as u64;
        for model in models {
            let event = mappers::event_to_domain(model)?;
            apply_event(&mut summary, &event)?;
            after_seq = event.seq;
        }
        if page_len < REBUILD_EVENT_PAGE_SIZE {
            break;
        }
    }
    if summary.last_event_seq == 0 {
        return Ok(None);
    }
    Ok(Some(summary))
}
