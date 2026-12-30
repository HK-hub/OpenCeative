//! SQLite 会话检查点与恢复操作日志仓储实现。

use std::collections::HashSet;

use oc_protocol::{CheckpointKind, CheckpointWorkspaceStatus};
use sea_orm::sea_query::Condition;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    CheckpointDraft, CheckpointRecord, CheckpointRestoreDraft, CheckpointRestoreRecord,
    CheckpointRestoreStatus, RepoFuture, SessionCheckpointRepository,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{ensure_session_exists, rowid};

/// SQLite 会话检查点仓储实现。
#[derive(Clone)]
pub struct SqliteSessionCheckpointRepository {
    db: SqliteConn,
}

impl SqliteSessionCheckpointRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SessionCheckpointRepository for SqliteSessionCheckpointRepository {
    fn create(
        &self,
        draft: CheckpointDraft,
    ) -> RepoFuture<'_, Result<CheckpointRecord, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &draft.session_id).await?;
            let latest = entities::session_checkpoint::Entity::find()
                .filter(entities::session_checkpoint::Column::SessionId.eq(&draft.session_id))
                .order_by_desc(entities::session_checkpoint::Column::Ordinal)
                .one(&tx)
                .await?;
            let ordinal = latest
                .map(|model| mappers::to_u64(model.ordinal).saturating_add(1))
                .unwrap_or(1);
            let model = mappers::checkpoint_to_active_model(&draft, ordinal)
                .insert(&tx)
                .await?;
            tx.commit().await?;
            mappers::checkpoint_to_domain(model)
        })
    }

    fn get(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> RepoFuture<'_, Result<Option<CheckpointRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let checkpoint_id = checkpoint_id.to_owned();
        Box::pin(async move {
            let model = entities::session_checkpoint::Entity::find_by_id(checkpoint_id)
                .one(&db)
                .await?;
            let Some(model) = model.filter(|model| model.session_id == session_id) else {
                return Ok(None);
            };
            Ok(Some(mappers::checkpoint_to_domain(model)?))
        })
    }

    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<CheckpointRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::session_checkpoint::Entity::find()
                .filter(entities::session_checkpoint::Column::SessionId.eq(&session_id))
                .order_by_desc(entities::session_checkpoint::Column::Ordinal)
                .order_by_desc(entities::session_checkpoint::Column::CreatedAtMs)
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::checkpoint_to_domain)
                .collect()
        })
    }

    fn delete(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let checkpoint_id = checkpoint_id.to_owned();
        Box::pin(async move {
            let result = entities::session_checkpoint::Entity::delete_many()
                .filter(entities::session_checkpoint::Column::SessionId.eq(&session_id))
                .filter(entities::session_checkpoint::Column::Id.eq(&checkpoint_id))
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }

    fn latest_for_anchor(
        &self,
        session_id: &str,
        anchor_message_id: Option<&str>,
        workspace_statuses: &[CheckpointWorkspaceStatus],
    ) -> RepoFuture<'_, Result<Option<CheckpointRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let anchor = anchor_message_id.map(str::to_owned);
        let statuses: Vec<String> = workspace_statuses
            .iter()
            .map(|status| status.as_str().to_owned())
            .collect();
        Box::pin(async move {
            let mut query = entities::session_checkpoint::Entity::find()
                .filter(entities::session_checkpoint::Column::SessionId.eq(&session_id));
            query =
                match &anchor {
                    Some(anchor) => query
                        .filter(entities::session_checkpoint::Column::AnchorMessageId.eq(anchor)),
                    None => query
                        .filter(entities::session_checkpoint::Column::AnchorMessageId.is_null()),
                };
            if !statuses.is_empty() {
                query = query
                    .filter(entities::session_checkpoint::Column::WorkspaceStatus.is_in(statuses));
            }
            let model = query
                .order_by_desc(entities::session_checkpoint::Column::CreatedAtMs)
                .order_by_desc(entities::session_checkpoint::Column::Ordinal)
                .one(&db)
                .await?;
            model.map(mappers::checkpoint_to_domain).transpose()
        })
    }

    fn referenced_by_incomplete_restore(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let checkpoint_id = checkpoint_id.to_owned();
        Box::pin(async move {
            let count = entities::session_checkpoint_restore::Entity::find()
                .filter(entities::session_checkpoint_restore::Column::SessionId.eq(&session_id))
                .filter(entities::session_checkpoint_restore::Column::Status.is_in([
                    CheckpointRestoreStatus::Prepared.as_str(),
                    CheckpointRestoreStatus::WorkspaceRestored.as_str(),
                ]))
                .filter(
                    Condition::any()
                        .add(
                            entities::session_checkpoint_restore::Column::CheckpointId
                                .eq(&checkpoint_id),
                        )
                        .add(
                            entities::session_checkpoint_restore::Column::SafetyCheckpointId
                                .eq(&checkpoint_id),
                        ),
                )
                .all(&db)
                .await?;
            Ok(!count.is_empty())
        })
    }

    fn prune(
        &self,
        session_id: &str,
        keep: usize,
        protected: &[String],
    ) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let protected: HashSet<String> = protected.iter().cloned().collect();
        Box::pin(async move {
            let tx = db.begin().await?;
            let models = entities::session_checkpoint::Entity::find()
                .filter(entities::session_checkpoint::Column::SessionId.eq(&session_id))
                .order_by_asc(entities::session_checkpoint::Column::Ordinal)
                .order_by_asc(rowid())
                .all(&tx)
                .await?;
            let referenced = restore_referenced_ids(&tx, &session_id).await?;
            let mut excess = models.len().saturating_sub(keep);
            let mut candidates: Vec<(u8, &entities::session_checkpoint::Model)> = models
                .iter()
                .filter(|model| !protected.contains(&model.id) && !referenced.contains(&model.id))
                .map(|model| (eviction_rank(&model.kind), model))
                .collect();
            candidates.sort_by(|(left_rank, left), (right_rank, right)| {
                left_rank
                    .cmp(right_rank)
                    .then_with(|| left.ordinal.cmp(&right.ordinal))
            });
            let mut deleted = Vec::new();
            for (_, model) in candidates {
                if excess == 0 {
                    break;
                }
                let result = entities::session_checkpoint::Entity::delete_by_id(model.id.clone())
                    .exec(&tx)
                    .await?;
                if result.rows_affected > 0 {
                    deleted.push(model.id.clone());
                    excess = excess.saturating_sub(1);
                }
            }
            tx.commit().await?;
            Ok(deleted)
        })
    }

    fn create_restore(
        &self,
        draft: CheckpointRestoreDraft,
    ) -> RepoFuture<'_, Result<CheckpointRestoreRecord, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &draft.session_id).await?;
            let model = mappers::restore_to_active_model(&draft).insert(&tx).await?;
            tx.commit().await?;
            mappers::restore_to_domain(model)
        })
    }

    fn update_restore_status(
        &self,
        id: &str,
        status: CheckpointRestoreStatus,
        error_code: Option<&str>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        let error_code = error_code.map(str::to_owned);
        Box::pin(async move {
            let Some(model) = entities::session_checkpoint_restore::Entity::find_by_id(id)
                .one(&db)
                .await?
            else {
                return Err(StoreError::NotFound("恢复操作记录不存在".to_owned()));
            };
            let mut active: entities::session_checkpoint_restore::ActiveModel = model.into();
            active.status = ActiveValue::Set(status.as_str().to_owned());
            active.error_code = ActiveValue::Set(error_code);
            active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now_ms));
            active.update(&db).await?;
            Ok(())
        })
    }

    fn get_restore(
        &self,
        id: &str,
    ) -> RepoFuture<'_, Result<Option<CheckpointRestoreRecord>, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let model = entities::session_checkpoint_restore::Entity::find_by_id(id)
                .one(&db)
                .await?;
            model.map(mappers::restore_to_domain).transpose()
        })
    }

    fn list_incomplete_restores(
        &self,
    ) -> RepoFuture<'_, Result<Vec<CheckpointRestoreRecord>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::session_checkpoint_restore::Entity::find()
                .filter(entities::session_checkpoint_restore::Column::Status.is_in([
                    CheckpointRestoreStatus::Prepared.as_str(),
                    CheckpointRestoreStatus::WorkspaceRestored.as_str(),
                ]))
                .order_by_asc(entities::session_checkpoint_restore::Column::CreatedAtMs)
                .all(&db)
                .await?;
            models.into_iter().map(mappers::restore_to_domain).collect()
        })
    }
}

async fn restore_referenced_ids(
    tx: &impl ConnectionTrait,
    session_id: &str,
) -> Result<HashSet<String>, StoreError> {
    let restores = entities::session_checkpoint_restore::Entity::find()
        .filter(entities::session_checkpoint_restore::Column::SessionId.eq(session_id))
        .filter(entities::session_checkpoint_restore::Column::Status.is_in([
            CheckpointRestoreStatus::Prepared.as_str(),
            CheckpointRestoreStatus::WorkspaceRestored.as_str(),
        ]))
        .all(tx)
        .await?;
    let mut referenced = HashSet::new();
    for restore in restores {
        referenced.insert(restore.checkpoint_id);
        if let Some(safety) = restore.safety_checkpoint_id {
            referenced.insert(safety);
        }
    }
    Ok(referenced)
}

fn eviction_rank(kind: &str) -> u8 {
    match CheckpointKind::parse(kind) {
        Some(CheckpointKind::AutoTurn) => 0,
        Some(CheckpointKind::Manual) => 1,
        Some(CheckpointKind::SafetyRestore | CheckpointKind::ForkBase) => 2,
        None => 3,
    }
}
