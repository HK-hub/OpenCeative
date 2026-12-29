//! SQLite 审批记录仓储实现。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::models::{ApprovalRecord, ApprovalResolution};
use crate::domain::repositories::{ApprovalRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::constants::EXPIRED_DECISION;

/// SQLite 审批仓储实现。
#[derive(Clone)]
pub struct SqliteApprovalRepository {
    db: SqliteConn,
}

impl SqliteApprovalRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl ApprovalRepository for SqliteApprovalRepository {
    fn create_pending(&self, record: ApprovalRecord) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            mappers::approval_to_model(record).insert(&db).await?;
            Ok(())
        })
    }

    fn resolve(
        &self,
        session_id: &str,
        approval_id: &str,
        decision: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<ApprovalResolution, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let approval_id = approval_id.to_owned();
        let decision = decision.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = entities::approval::Entity::find_by_id(&approval_id)
                .one(&tx)
                .await?;
            let Some(model) = model else {
                return Ok(ApprovalResolution::NotFound);
            };
            if model.session_id != session_id {
                return Ok(ApprovalResolution::NotFound);
            }
            if model.decision.is_some() {
                return Ok(ApprovalResolution::AlreadyResolved);
            }
            if is_expired(&model, now_ms) {
                set_decision(&tx, model, EXPIRED_DECISION).await?;
                tx.commit().await?;
                return Ok(ApprovalResolution::Expired);
            }
            set_decision(&tx, model, &decision).await?;
            tx.commit().await?;
            Ok(ApprovalResolution::Resolved)
        })
    }

    fn expire_pending(&self, now_ms: u64) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let models = entities::approval::Entity::find()
                .filter(entities::approval::Column::Decision.eq(Option::<String>::None))
                .all(&tx)
                .await?;
            let mut expired_ids = Vec::new();
            for model in models {
                if is_expired(&model, now_ms) {
                    let id = model.id.clone();
                    set_decision(&tx, model, EXPIRED_DECISION).await?;
                    expired_ids.push(id);
                }
            }
            tx.commit().await?;
            Ok(expired_ids)
        })
    }

    fn list_pending(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<ApprovalRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::approval::Entity::find()
                .filter(entities::approval::Column::SessionId.eq(&session_id))
                .filter(entities::approval::Column::Decision.eq(Option::<String>::None))
                .order_by_asc(entities::approval::Column::CreatedAtMs)
                .all(&db)
                .await?;
            Ok(models
                .into_iter()
                .map(mappers::approval_to_domain)
                .collect())
        })
    }
}

fn is_expired(model: &entities::approval::Model, now_ms: u64) -> bool {
    model
        .expires_at_ms
        .is_some_and(|expires| expires < mappers::to_i64(now_ms))
}

async fn set_decision(
    tx: &sea_orm::DatabaseTransaction,
    model: entities::approval::Model,
    decision: &str,
) -> Result<(), StoreError> {
    let mut active = model.into_active_model();
    active.decision = ActiveValue::Set(Some(decision.to_owned()));
    active.update(tx).await?;
    Ok(())
}
