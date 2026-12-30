//! 活动时间线共享查询：头指针、祖先链与血统判定。

use std::collections::{HashMap, HashSet};

use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

use super::helpers::rowid;

/// 读取时间线行：`None` 表示无行；`Some(None)` 表示显式空对话。
pub(super) async fn timeline_head<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Option<Option<String>>, StoreError> {
    let row = entities::session_timeline::Entity::find_by_id(session_id.to_owned())
        .one(connection)
        .await?;
    Ok(row.map(|model| model.head_message_id))
}

/// 当前活动头：有行取行值；无行取最近一条消息。
pub(super) async fn active_head_id<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
) -> Result<Option<String>, StoreError> {
    if let Some(head) = timeline_head(connection, session_id).await? {
        return Ok(head);
    }
    let latest = entities::message::Entity::find()
        .filter(entities::message::Column::SessionId.eq(session_id))
        .order_by_desc(rowid())
        .one(connection)
        .await?;
    Ok(latest.map(|model| model.id))
}

/// 从指定头沿 `parent_id` 回溯得到 root → head 的消息链。
pub(super) async fn chain_models<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    head: Option<&str>,
) -> Result<Vec<entities::message::Model>, StoreError> {
    let Some(head) = head else {
        return Ok(Vec::new());
    };
    let models = entities::message::Entity::find()
        .filter(entities::message::Column::SessionId.eq(session_id))
        .order_by_asc(rowid())
        .all(connection)
        .await?;
    let by_id: HashMap<&str, &entities::message::Model> = models
        .iter()
        .map(|model| (model.id.as_str(), model))
        .collect();
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = Some(head.to_owned());
    while let Some(id) = cursor {
        if !visited.insert(id.clone()) {
            return Err(StoreError::InvalidData(format!(
                "会话 {session_id} 的消息父链存在环"
            )));
        }
        let model = by_id.get(id.as_str()).copied().ok_or_else(|| {
            StoreError::InvalidData(format!("会话 {session_id} 的活动头或父消息缺失：{id}"))
        })?;
        chain.push(model.clone());
        cursor = model.parent_id.clone();
    }
    chain.reverse();
    Ok(chain)
}

/// 返回指定头的祖先链 ID（root → head）。
pub(super) async fn chain_ids<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    head: Option<&str>,
) -> Result<Vec<String>, StoreError> {
    let chain = chain_models(connection, session_id, head).await?;
    Ok(chain.into_iter().map(|model| model.id).collect())
}

/// 判断 `ancestor_id` 是否位于 `descendant_id` 的祖先链上（含自身）。
pub(super) async fn is_ancestor_in_connection<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    ancestor_id: &str,
    descendant_id: &str,
) -> Result<bool, StoreError> {
    let chain = chain_ids(connection, session_id, Some(descendant_id)).await?;
    Ok(chain.iter().any(|id| id == ancestor_id))
}
