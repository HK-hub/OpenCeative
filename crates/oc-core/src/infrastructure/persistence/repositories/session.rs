//! SQLite 会话仓储实现。

use std::collections::HashMap;

use oc_protocol::{CreateSessionParams, EventKind, Session, SessionController, WorktreeRef, modes};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, ExprTrait, PaginatorTrait,
    QueryFilter, QueryOrder, TransactionTrait,
};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::{ForkSessionPlan, RepoFuture, SessionRepository, SessionUpdate};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, new_id, now_ms};

/// SQLite 会话仓储实现。
#[derive(Clone)]
pub struct SqliteSessionRepository {
    db: SqliteConn,
}

impl SqliteSessionRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SessionRepository for SqliteSessionRepository {
    fn create_session(
        &self,
        params: CreateSessionParams,
    ) -> RepoFuture<'_, Result<Session, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let session = create_session_in_tx(&tx, params).await?;
            tx.commit().await?;
            Ok(session)
        })
    }

    fn create_subagent_session(
        &self,
        parent_session_id: &str,
        title: String,
    ) -> RepoFuture<'_, Result<Session, StoreError>> {
        let db = self.db.clone();
        let parent_session_id = parent_session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let parent = entities::session::Entity::find_by_id(&parent_session_id)
                .filter(entities::session::Column::Deleted.eq(false))
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(parent_session_id.clone()))?;
            let session = create_subagent_in_tx(&tx, parent, title, &parent_session_id).await?;
            tx.commit().await?;
            Ok(session)
        })
    }

    fn fork_session(&self, plan: ForkSessionPlan) -> RepoFuture<'_, Result<Session, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let session = super::session_fork::fork_session_in_tx(&tx, &plan).await?;
            tx.commit().await?;
            Ok(session)
        })
    }

    fn get_session(&self, session_id: &str) -> RepoFuture<'_, Result<Option<Session>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let Some(session) = entities::session::Entity::find_by_id(&session_id)
                .filter(entities::session::Column::Deleted.eq(false))
                .one(&db)
                .await?
            else {
                return Ok(None);
            };
            let worktree = entities::worktree::Entity::find_by_id(&session_id)
                .one(&db)
                .await?;
            Ok(Some(mappers::session_to_domain(session, worktree)))
        })
    }

    fn list_sessions(&self) -> RepoFuture<'_, Result<Vec<Session>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let sessions = entities::session::Entity::find()
                .filter(entities::session::Column::Deleted.eq(false))
                .order_by_asc(entities::session::Column::CreatedAtMs)
                .order_by_asc(entities::session::Column::Id)
                .all(&db)
                .await?;
            let worktrees: HashMap<_, _> = entities::worktree::Entity::find()
                .all(&db)
                .await?
                .into_iter()
                .map(|worktree| (worktree.session_id.clone(), worktree))
                .collect();
            Ok(sessions
                .into_iter()
                .map(|session| {
                    let worktree = worktrees.get(&session.id).cloned();
                    mappers::session_to_domain(session, worktree)
                })
                .collect())
        })
    }

    fn session_count(&self) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            Ok(entities::session::Entity::find()
                .filter(entities::session::Column::Deleted.eq(false))
                .count(&db)
                .await?)
        })
    }

    fn update_session(
        &self,
        session_id: &str,
        update: SessionUpdate,
    ) -> RepoFuture<'_, Result<Session, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = entities::session::Entity::find_by_id(&session_id)
                .filter(entities::session::Column::Deleted.eq(false))
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(session_id.clone()))?;
            let worktree = entities::worktree::Entity::find_by_id(&session_id)
                .one(&tx)
                .await?;
            let now = now_ms();
            let mut active: entities::session::ActiveModel = model.into();
            let mut changed = false;
            if let Some(cwd) = update.cwd {
                active.cwd = ActiveValue::Set(cwd);
                changed = true;
            }
            if let Some(title) = update.title {
                active.title = ActiveValue::Set(title);
                changed = true;
            }
            if let Some(mode) = update.mode {
                if !modes::is_valid(&mode) {
                    return Err(StoreError::InvalidData(format!("不支持的工作模式：{mode}")));
                }
                active.mode = ActiveValue::Set(mode);
                changed = true;
            }
            let profile = if update.clear_agent_profile {
                Some(None)
            } else {
                update.agent_profile.map(Some)
            };
            if let Some(profile) = profile {
                active.agent_profile = ActiveValue::Set(profile);
                changed = true;
            }
            if !changed {
                let session = mappers::session_to_domain(
                    entities::session::Entity::find_by_id(&session_id)
                        .filter(entities::session::Column::Deleted.eq(false))
                        .one(&tx)
                        .await?
                        .ok_or_else(|| StoreError::SessionNotFound(session_id.clone()))?,
                    worktree,
                );
                tx.commit().await?;
                return Ok(session);
            }
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
            let updated = active.update(&tx).await?;
            let session = mappers::session_to_domain(updated, worktree);
            let payload = json!({
                event_payload::TITLE: session.title.clone(),
                event_payload::MODE: session.mode.clone(),
                event_payload::AGENT_PROFILE: session.agent_profile.clone(),
            });
            append_event_in_connection(&tx, &session_id, EventKind::SessionUpdated, payload, now)
                .await?;
            tx.commit().await?;
            Ok(session)
        })
    }

    fn archive_session(
        &self,
        session_id: &str,
        archived: bool,
    ) -> RepoFuture<'_, Result<Session, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = entities::session::Entity::find_by_id(&session_id)
                .filter(entities::session::Column::Deleted.eq(false))
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(session_id.clone()))?;
            let worktree = entities::worktree::Entity::find_by_id(&session_id)
                .one(&tx)
                .await?;
            let now = now_ms();
            let mut active: entities::session::ActiveModel = model.into();
            active.archived = ActiveValue::Set(archived);
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
            let updated = active.update(&tx).await?;
            let session = mappers::session_to_domain(updated, worktree);
            append_event_in_connection(
                &tx,
                &session_id,
                EventKind::SessionArchived,
                json!({ event_payload::ARCHIVED: archived }),
                now,
            )
            .await?;
            tx.commit().await?;
            Ok(session)
        })
    }

    fn delete_session(&self, session_id: &str) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = entities::session::Entity::find_by_id(&session_id)
                .filter(entities::session::Column::Deleted.eq(false))
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(session_id.clone()))?;
            let now = now_ms();
            let mut active: entities::session::ActiveModel = model.into();
            active.deleted = ActiveValue::Set(true);
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
            active.update(&tx).await?;
            append_event_in_connection(
                &tx,
                &session_id,
                EventKind::SessionDeleted,
                json!({ event_payload::DELETED: true }),
                now,
            )
            .await?;
            tx.commit().await?;
            Ok(())
        })
    }

    fn archived_session_ids(&self) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let ids = entities::session::Entity::find()
                .filter(
                    entities::session::Column::Deleted
                        .eq(false)
                        .and(entities::session::Column::Archived.eq(true)),
                )
                .order_by_asc(entities::session::Column::CreatedAtMs)
                .order_by_asc(entities::session::Column::Id)
                .all(&db)
                .await?
                .into_iter()
                .map(|model| model.id)
                .collect();
            Ok(ids)
        })
    }
}

async fn create_session_in_tx(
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
    insert_session_row(tx, &session_id, &params, &cwd, now).await?;
    if let Some(worktree) = &params.worktree {
        insert_worktree_row(tx, &session_id, worktree, now).await?;
    }
    let payload = json!({
        event_payload::TITLE: params.title.clone(),
        event_payload::CWD: cwd.clone(),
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

async fn create_subagent_in_tx(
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
    Ok(Session {
        id: session_id,
        project_id: parent.project_id,
        mode: parent.mode,
        agent_profile: None,
        title,
        cwd: parent.cwd,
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
