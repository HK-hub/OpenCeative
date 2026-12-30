//! SQLite 用户问题组仓储实现：状态条件迁移保证并发提交只生效一次。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{QuestionRepository, QuestionTransition, RepoFuture};
use crate::harness::question::{QuestionRecord, QuestionStatus};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

const INVALID_CLOSE_STATUS: &str = "问题组关闭状态只能是 cancelled 或 expired";

/// SQLite 用户问题组仓储实现。
#[derive(Clone)]
pub struct SqliteQuestionRepository {
    db: SqliteConn,
}

impl SqliteQuestionRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl QuestionRepository for SqliteQuestionRepository {
    fn create_pending(&self, record: QuestionRecord) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            mappers::question_to_model(record)?.insert(&db).await?;
            Ok(())
        })
    }

    fn get_pending(
        &self,
        question_id: &str,
    ) -> RepoFuture<'_, Result<Option<QuestionRecord>, StoreError>> {
        let db = self.db.clone();
        let question_id = question_id.to_owned();
        Box::pin(async move {
            let model = entities::question_request::Entity::find_by_id(&question_id)
                .one(&db)
                .await?;
            let Some(model) = model else {
                return Ok(None);
            };
            if model.status != QuestionStatus::Pending.as_str() {
                return Ok(None);
            }
            Ok(Some(mappers::question_to_domain(model)?))
        })
    }

    fn list_pending(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<QuestionRecord>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::question_request::Entity::find()
                .filter(entities::question_request::Column::SessionId.eq(&session_id))
                .filter(
                    entities::question_request::Column::Status.eq(QuestionStatus::Pending.as_str()),
                )
                .order_by_asc(entities::question_request::Column::CreatedAtMs)
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::question_to_domain)
                .collect()
        })
    }

    fn list_all_pending(&self) -> RepoFuture<'_, Result<Vec<QuestionRecord>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let models = entities::question_request::Entity::find()
                .filter(
                    entities::question_request::Column::Status.eq(QuestionStatus::Pending.as_str()),
                )
                .order_by_asc(entities::question_request::Column::CreatedAtMs)
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::question_to_domain)
                .collect()
        })
    }

    fn mark_resolved(
        &self,
        question_id: &str,
        answers_json: &str,
        supplement: Option<&str>,
        resolved_at_ms: u64,
    ) -> RepoFuture<'_, Result<QuestionTransition, StoreError>> {
        let db = self.db.clone();
        let question_id = question_id.to_owned();
        let answers_json = answers_json.to_owned();
        let supplement = supplement.map(str::to_owned);
        Box::pin(async move {
            let tx = db.begin().await?;
            let Some(model) = entities::question_request::Entity::find_by_id(&question_id)
                .one(&tx)
                .await?
            else {
                tx.commit().await?;
                return Ok(QuestionTransition::NotFound);
            };
            if model.status != QuestionStatus::Pending.as_str() {
                tx.commit().await?;
                return Ok(QuestionTransition::AlreadyClosed);
            }
            let mut active = model.into_active_model();
            active.status = ActiveValue::Set(QuestionStatus::Resolved.as_str().to_owned());
            active.answers_json = ActiveValue::Set(Some(answers_json));
            active.supplement = ActiveValue::Set(supplement);
            active.resolved_at_ms = ActiveValue::Set(Some(mappers::to_i64(resolved_at_ms)));
            active.update(&tx).await?;
            tx.commit().await?;
            Ok(QuestionTransition::Resolved)
        })
    }

    fn mark_closed(
        &self,
        question_id: &str,
        status: QuestionStatus,
        resolved_at_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let question_id = question_id.to_owned();
        Box::pin(async move {
            if !matches!(status, QuestionStatus::Cancelled | QuestionStatus::Expired) {
                return Err(StoreError::InvalidData(INVALID_CLOSE_STATUS.to_owned()));
            }
            let tx = db.begin().await?;
            let Some(model) = entities::question_request::Entity::find_by_id(&question_id)
                .one(&tx)
                .await?
            else {
                tx.commit().await?;
                return Ok(false);
            };
            if model.status != QuestionStatus::Pending.as_str() {
                tx.commit().await?;
                return Ok(false);
            }
            let mut active = model.into_active_model();
            active.status = ActiveValue::Set(status.as_str().to_owned());
            active.resolved_at_ms = ActiveValue::Set(Some(mappers::to_i64(resolved_at_ms)));
            active.update(&tx).await?;
            tx.commit().await?;
            Ok(true)
        })
    }
}
