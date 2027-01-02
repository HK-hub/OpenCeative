//! SQLite 会话仓储实现（创建/子代理/分叉/查询/更新/归档/软删除）。

use std::collections::HashMap;

use oc_protocol::{CreateSessionParams, EventKind, Session, modes};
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

use self::helpers::{create_session_in_tx, create_subagent_in_tx};
use super::helpers::{append_event_in_connection, now_ms};

mod helpers;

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
            Ok(Some(mappers::session_to_domain(session, worktree)?))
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
            sessions
                .into_iter()
                .map(|session| {
                    let worktree = worktrees.get(&session.id).cloned();
                    mappers::session_to_domain(session, worktree)
                })
                .collect()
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
            if let Some(additional_dirs) = update.additional_dirs {
                active.additional_dirs = ActiveValue::Set(serde_json::to_string(&additional_dirs)?);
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
                )?;
                tx.commit().await?;
                return Ok(session);
            }
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
            let updated = active.update(&tx).await?;
            let session = mappers::session_to_domain(updated, worktree)?;
            let payload = json!({
                event_payload::TITLE: session.title.clone(),
                event_payload::MODE: session.mode.clone(),
                event_payload::AGENT_PROFILE: session.agent_profile.clone(),
                event_payload::ADDITIONAL_DIRS: session.additional_dirs.clone(),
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
            let session = mappers::session_to_domain(updated, worktree)?;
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
