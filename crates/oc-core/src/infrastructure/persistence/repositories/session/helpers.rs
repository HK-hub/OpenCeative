//! 会话仓储的私有写入辅助：创建会话/子代理行、worktree 行与事件追加。

use oc_protocol::{CreateSessionParams, EventKind, Session, SessionController, WorktreeRef, modes};
use sea_orm::{ActiveModelTrait, ActiveValue, EntityTrait};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::helpers::{append_event_in_connection, new_id, now_ms};

pub(super) async fn create_session_in_tx(
    tx: &sea_orm::DatabaseTransaction,
    mut params: CreateSessionParams,
) -> Result<Session, StoreError> {
    let project = entities::project::Entity::find_by_id(&params.project_id)
        .one(tx)
        .await?
        .ok_or_else(|| StoreError::ProjectNotFound(params.project_id.clone()))?;
    let session_id = new_id();
    let now = now_ms();
    let cwd = params.worktree.as_ref().map_or_else(
        || params.cwd.clone().unwrap_or_else(|| project.path.clone()),
        |worktree| worktree.path.clone(),
    );
    let mode = params
        .mode
        .take()
        .unwrap_or_else(|| modes::DEFAULT.to_owned());
    if !modes::is_valid(&mode) {
        return Err(StoreError::InvalidData(format!("不支持的工作模式：{mode}")));
    }
    params.mode = Some(mode.clone());
    let additional_dirs = std::mem::take(&mut params.additional_dirs);
    let additional_dirs_json = serde_json::to_string(&additional_dirs)?;
    insert_session_row(tx, &session_id, &params, &cwd, &additional_dirs_json, now).await?;
    if let Some(worktree) = &params.worktree {
        insert_worktree_row(tx, &session_id, worktree, now).await?;
    }
    let payload = json!({
        event_payload::TITLE: params.title.clone(),
        event_payload::CWD: cwd.clone(),
        event_payload::ADDITIONAL_DIRS: additional_dirs.clone(),
        event_payload::MODE: mode.clone(),
        event_payload::AGENT_PROFILE: params.agent_profile.clone(),
    });
    append_event_in_connection(tx, &session_id, EventKind::SessionCreated, payload, now).await?;
    Ok(Session {
        id: session_id,
        project_id: params.project_id,
        mode,
        agent_profile: params.agent_profile,
        title: params.title,
        cwd,
        additional_dirs,
        worktree: params.worktree,
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        forked_from_session_id: None,
        forked_from_message_id: None,
        forked_at_ms: None,
        created_at_ms: now,
        updated_at_ms: now,
    })
}

async fn insert_session_row(
    tx: &sea_orm::DatabaseTransaction,
    session_id: &str,
    params: &CreateSessionParams,
    cwd: &str,
    additional_dirs_json: &str,
    now: u64,
) -> Result<(), StoreError> {
    entities::session::ActiveModel {
        id: ActiveValue::Set(session_id.to_owned()),
        project_id: ActiveValue::Set(params.project_id.clone()),
        mode: ActiveValue::Set(
            params
                .mode
                .clone()
                .unwrap_or_else(|| modes::DEFAULT.to_owned()),
        ),
        agent_profile: ActiveValue::Set(params.agent_profile.clone()),
        title: ActiveValue::Set(params.title.clone()),
        cwd: ActiveValue::Set(cwd.to_owned()),
        additional_dirs: ActiveValue::Set(additional_dirs_json.to_owned()),
        parent_session_id: ActiveValue::Set(None),
        delegation_depth: ActiveValue::Set(0),
        controller_client_id: ActiveValue::Set(None),
        controller_lease_epoch: ActiveValue::Set(0),
        forked_from_session_id: ActiveValue::Set(None),
        forked_from_message_id: ActiveValue::Set(None),
        forked_at_ms: ActiveValue::Set(None),
        archived: ActiveValue::Set(false),
        deleted: ActiveValue::Set(false),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
        updated_at_ms: ActiveValue::Set(mappers::to_i64(now)),
    }
    .insert(tx)
    .await?;
    Ok(())
}

pub(super) async fn create_subagent_in_tx(
    tx: &sea_orm::DatabaseTransaction,
    parent: entities::session::Model,
    title: String,
    parent_session_id: &str,
) -> Result<Session, StoreError> {
    let depth = next_delegation_depth(&parent)?;
    let session_id = new_id();
    let now = now_ms();
    let fields = SubagentSessionFields {
        session_id: &session_id,
        title: &title,
        parent_session_id,
        depth,
        now_ms: now,
    };
    new_subagent_model(&parent, &fields).insert(tx).await?;
    append_subagent_created_event(tx, &parent, &fields).await?;
    let controller = parent
        .controller_client_id
        .map(|client_id| SessionController {
            client_id,
            lease_epoch: mappers::to_u64(parent.controller_lease_epoch),
        });
    let additional_dirs = mappers::decode_additional_dirs(&parent.additional_dirs)?;
    Ok(Session {
        id: session_id,
        project_id: parent.project_id,
        mode: parent.mode,
        agent_profile: None,
        title,
        cwd: parent.cwd,
        additional_dirs,
        worktree: None,
        parent_session_id: Some(parent_session_id.to_owned()),
        delegation_depth: depth,
        controller,
        forked_from_session_id: None,
        forked_from_message_id: None,
        forked_at_ms: None,
        created_at_ms: now,
        updated_at_ms: now,
    })
}

struct SubagentSessionFields<'a> {
    session_id: &'a str,
    title: &'a str,
    parent_session_id: &'a str,
    depth: u32,
    now_ms: u64,
}

fn next_delegation_depth(parent: &entities::session::Model) -> Result<u32, StoreError> {
    let parent_depth = u32::try_from(parent.delegation_depth)
        .map_err(|_| StoreError::InvalidData("父会话委派深度无效".to_owned()))?;
    parent_depth
        .checked_add(1)
        .ok_or_else(|| StoreError::InvalidData("子代理委派深度溢出".to_owned()))
}

fn new_subagent_model(
    parent: &entities::session::Model,
    fields: &SubagentSessionFields<'_>,
) -> entities::session::ActiveModel {
    entities::session::ActiveModel {
        id: ActiveValue::Set(fields.session_id.to_owned()),
        project_id: ActiveValue::Set(parent.project_id.clone()),
        mode: ActiveValue::Set(parent.mode.clone()),
        agent_profile: ActiveValue::Set(None),
        title: ActiveValue::Set(fields.title.to_owned()),
        cwd: ActiveValue::Set(parent.cwd.clone()),
        additional_dirs: ActiveValue::Set(parent.additional_dirs.clone()),
        parent_session_id: ActiveValue::Set(Some(fields.parent_session_id.to_owned())),
        delegation_depth: ActiveValue::Set(mappers::to_i64(u64::from(fields.depth))),
        controller_client_id: ActiveValue::Set(parent.controller_client_id.clone()),
        controller_lease_epoch: ActiveValue::Set(parent.controller_lease_epoch),
        forked_from_session_id: ActiveValue::Set(None),
        forked_from_message_id: ActiveValue::Set(None),
        forked_at_ms: ActiveValue::Set(None),
        archived: ActiveValue::Set(false),
        deleted: ActiveValue::Set(false),
        created_at_ms: ActiveValue::Set(mappers::to_i64(fields.now_ms)),
        updated_at_ms: ActiveValue::Set(mappers::to_i64(fields.now_ms)),
    }
}

async fn append_subagent_created_event(
    tx: &sea_orm::DatabaseTransaction,
    parent: &entities::session::Model,
    fields: &SubagentSessionFields<'_>,
) -> Result<(), StoreError> {
    let payload = json!({
        event_payload::TITLE: fields.title,
        event_payload::CWD: parent.cwd.clone(),
        event_payload::ADDITIONAL_DIRS: parent.additional_dirs.clone(),
        event_payload::PARENT_SESSION_ID: fields.parent_session_id,
        event_payload::DELEGATION_DEPTH: fields.depth,
        event_payload::MODE: parent.mode.clone(),
    });
    append_event_in_connection(
        tx,
        fields.session_id,
        EventKind::SessionCreated,
        payload,
        fields.now_ms,
    )
    .await?;
    Ok(())
}

async fn insert_worktree_row(
    tx: &sea_orm::DatabaseTransaction,
    session_id: &str,
    worktree: &WorktreeRef,
    now: u64,
) -> Result<(), StoreError> {
    entities::worktree::ActiveModel {
        session_id: ActiveValue::Set(session_id.to_owned()),
        branch: ActiveValue::Set(worktree.branch.clone()),
        base_branch: ActiveValue::Set(worktree.base_branch.clone()),
        path: ActiveValue::Set(worktree.path.clone()),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
    }
    .insert(tx)
    .await?;
    Ok(())
}
