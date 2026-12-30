//! 会话分叉：在同一事务内复制会话元数据、全部消息与当前待办清单。

use std::collections::HashMap;

use oc_protocol::{EventKind, Session, WorktreeRef};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter,
    QueryOrder,
};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, new_id, now_ms, rowid};

/// 分叉会话标题最大字符数。
const MAX_FORK_TITLE_CHARS: usize = 200;
/// 未指定标题时的分叉标题后缀。
const FORK_TITLE_SUFFIX: &str = " (fork)";
/// 源标题为空时使用的兜底标题。
const DEFAULT_FORK_TITLE: &str = "fork";

pub(super) async fn fork_session_in_tx<C: ConnectionTrait>(
    connection: &C,
    source_session_id: &str,
    title: Option<String>,
    up_to_message_id: Option<&str>,
) -> Result<Session, StoreError> {
    let source = entities::session::Entity::find_by_id(source_session_id)
        .one(connection)
        .await?
        .ok_or_else(|| StoreError::SessionNotFound(source_session_id.to_owned()))?;
    if source.parent_session_id.is_some() {
        return Err(StoreError::InvalidData("子代理会话不支持分叉".to_owned()));
    }
    let target_session_id = new_id();
    let now = now_ms();
    let title = resolve_fork_title(&source.title, title)?;
    insert_forked_session(connection, &source, &target_session_id, &title, now).await?;
    let worktree = copy_worktree(connection, source_session_id, &target_session_id, now).await?;
    copy_messages(
        connection,
        source_session_id,
        &target_session_id,
        up_to_message_id,
    )
    .await?;
    copy_todos(connection, source_session_id, &target_session_id).await?;
    let payload = json!({
        event_payload::TITLE: title.clone(),
        event_payload::CWD: source.cwd.clone(),
        event_payload::MODE: source.mode.clone(),
        event_payload::AGENT_PROFILE: source.agent_profile.clone(),
        event_payload::FORKED_FROM_SESSION_ID: source_session_id,
    });
    append_event_in_connection(
        connection,
        &target_session_id,
        EventKind::SessionCreated,
        payload,
        now,
    )
    .await?;
    Ok(Session {
        id: target_session_id,
        project_id: source.project_id,
        mode: source.mode,
        agent_profile: source.agent_profile,
        title,
        cwd: source.cwd,
        worktree: worktree.map(|worktree| WorktreeRef {
            branch: worktree.branch,
            base_branch: worktree.base_branch,
            path: worktree.path,
        }),
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        created_at_ms: now,
        updated_at_ms: now,
    })
}

fn resolve_fork_title(source_title: &str, requested: Option<String>) -> Result<String, StoreError> {
    match requested {
        Some(title) => {
            let trimmed = title.trim();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_FORK_TITLE_CHARS {
                return Err(StoreError::InvalidData(format!(
                    "分叉会话标题不能为空且不能超过 {MAX_FORK_TITLE_CHARS} 个字符"
                )));
            }
            Ok(trimmed.to_owned())
        }
        None => {
            let base = source_title.trim();
            if base.is_empty() {
                Ok(DEFAULT_FORK_TITLE.to_owned())
            } else {
                Ok(format!("{base}{FORK_TITLE_SUFFIX}"))
            }
        }
    }
}

async fn insert_forked_session<C: ConnectionTrait>(
    connection: &C,
    source: &entities::session::Model,
    target_session_id: &str,
    title: &str,
    now: u64,
) -> Result<(), StoreError> {
    entities::session::ActiveModel {
        id: ActiveValue::Set(target_session_id.to_owned()),
        project_id: ActiveValue::Set(source.project_id.clone()),
        mode: ActiveValue::Set(source.mode.clone()),
        agent_profile: ActiveValue::Set(source.agent_profile.clone()),
        title: ActiveValue::Set(title.to_owned()),
        cwd: ActiveValue::Set(source.cwd.clone()),
        parent_session_id: ActiveValue::Set(None),
        delegation_depth: ActiveValue::Set(0),
        controller_client_id: ActiveValue::Set(None),
        controller_lease_epoch: ActiveValue::Set(0),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
        updated_at_ms: ActiveValue::Set(mappers::to_i64(now)),
    }
    .insert(connection)
    .await?;
    Ok(())
}

async fn copy_worktree<C: ConnectionTrait>(
    connection: &C,
    source_session_id: &str,
    target_session_id: &str,
    now: u64,
) -> Result<Option<entities::worktree::Model>, StoreError> {
    let Some(source) = entities::worktree::Entity::find_by_id(source_session_id)
        .one(connection)
        .await?
    else {
        return Ok(None);
    };
    let copied = entities::worktree::Model {
        session_id: target_session_id.to_owned(),
        branch: source.branch,
        base_branch: source.base_branch,
        path: source.path,
        created_at_ms: mappers::to_i64(now),
    };
    entities::worktree::ActiveModel {
        session_id: ActiveValue::Set(copied.session_id.clone()),
        branch: ActiveValue::Set(copied.branch.clone()),
        base_branch: ActiveValue::Set(copied.base_branch.clone()),
        path: ActiveValue::Set(copied.path.clone()),
        created_at_ms: ActiveValue::Set(copied.created_at_ms),
    }
    .insert(connection)
    .await?;
    Ok(Some(copied))
}

async fn copy_messages<C: ConnectionTrait>(
    connection: &C,
    source_session_id: &str,
    target_session_id: &str,
    up_to_message_id: Option<&str>,
) -> Result<(), StoreError> {
    let messages = entities::message::Entity::find()
        .filter(entities::message::Column::SessionId.eq(source_session_id))
        .order_by_asc(rowid())
        .all(connection)
        .await?;
    let end = match up_to_message_id {
        Some(boundary) => messages
            .iter()
            .position(|message| message.id == boundary)
            .map(|index| index + 1)
            .ok_or_else(|| StoreError::InvalidData("分叉边界消息不存在于源会话".to_owned()))?,
        None => messages.len(),
    };
    let mut id_map: HashMap<String, String> = HashMap::new();
    let mut previous_id: Option<String> = None;
    for message in messages.into_iter().take(end) {
        let message_id = new_id();
        id_map.insert(message.id, message_id.clone());
        let parent_id = message
            .parent_id
            .as_ref()
            .and_then(|old| id_map.get(old).cloned())
            .or_else(|| previous_id.clone());
        entities::message::ActiveModel {
            id: ActiveValue::Set(message_id.clone()),
            session_id: ActiveValue::Set(target_session_id.to_owned()),
            parent_id: ActiveValue::Set(parent_id),
            role: ActiveValue::Set(message.role),
            content_json: ActiveValue::Set(message.content_json),
            attachments_json: ActiveValue::Set(message.attachments_json),
            created_at_ms: ActiveValue::Set(message.created_at_ms),
            tool_calls_json: ActiveValue::Set(message.tool_calls_json),
            reasoning_json: ActiveValue::Set(message.reasoning_json),
            tool_call_id: ActiveValue::Set(message.tool_call_id),
        }
        .insert(connection)
        .await?;
        previous_id = Some(message_id);
    }
    Ok(())
}

async fn copy_todos<C: ConnectionTrait>(
    connection: &C,
    source_session_id: &str,
    target_session_id: &str,
) -> Result<(), StoreError> {
    let todos = entities::session_todo::Entity::find()
        .filter(entities::session_todo::Column::SessionId.eq(source_session_id))
        .order_by_asc(entities::session_todo::Column::Position)
        .all(connection)
        .await?;
    for todo in todos {
        entities::session_todo::ActiveModel {
            session_id: ActiveValue::Set(target_session_id.to_owned()),
            position: ActiveValue::Set(todo.position),
            content: ActiveValue::Set(todo.content),
            status: ActiveValue::Set(todo.status),
            active_form: ActiveValue::Set(todo.active_form),
            updated_at_ms: ActiveValue::Set(todo.updated_at_ms),
        }
        .insert(connection)
        .await?;
    }
    Ok(())
}
