//! SQLite 会话仓储实现。

use std::collections::HashMap;

use oc_protocol::{CreateSessionParams, EventKind, Session, WorktreeRef};
use sea_orm::{
    ActiveModelTrait, ActiveValue, DatabaseConnection, EntityTrait, PaginatorTrait, QueryOrder,
    TransactionTrait,
};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, SessionRepository};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, new_id, now_ms};

/// SQLite 会话仓储实现。
#[derive(Clone)]
pub struct SqliteSessionRepository {
    db: DatabaseConnection,
}

impl SqliteSessionRepository {
    /// 使用共享数据库连接创建仓储。
    pub fn new(db: DatabaseConnection) -> Self {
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

    fn get_session(&self, session_id: &str) -> RepoFuture<'_, Result<Option<Session>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let Some(session) = entities::session::Entity::find_by_id(&session_id)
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
        Box::pin(async move { Ok(entities::session::Entity::find().count(&db).await?) })
    }
}

async fn create_session_in_tx(
    tx: &sea_orm::DatabaseTransaction,
    params: CreateSessionParams,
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
    insert_session_row(tx, &session_id, &params, &cwd, now).await?;
    if let Some(worktree) = &params.worktree {
        insert_worktree_row(tx, &session_id, worktree, now).await?;
    }
    let payload = json!({
        event_payload::TITLE: params.title.clone(),
        event_payload::CWD: cwd.clone(),
    });
    append_event_in_connection(tx, &session_id, EventKind::SessionCreated, payload, now).await?;
    Ok(Session {
        id: session_id,
        project_id: params.project_id,
        title: params.title,
        cwd,
        worktree: params.worktree,
        controller: None,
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
        title: ActiveValue::Set(params.title.clone()),
        cwd: ActiveValue::Set(cwd.to_owned()),
        controller_client_id: ActiveValue::Set(None),
        controller_lease_epoch: ActiveValue::Set(0),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now)),
        updated_at_ms: ActiveValue::Set(mappers::to_i64(now)),
    }
    .insert(tx)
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
