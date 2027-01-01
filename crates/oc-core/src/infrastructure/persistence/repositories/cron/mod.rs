//! SQLite Cron 仓储：调度定义 CRUD、配额事务与 CAS 更新。
//!
//! 本目录装配：
//! - `mod.rs`：仓储结构、调度定义读写与配额事务；
//! - `runs.rs`：到期查询、CAS 认领、运行记录回写、过期与中断恢复。

mod runs;

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{CronRepository, RepoFuture};
use crate::harness::cron::{
    CronDraft, CronRun, CronRunFinish, CronRunStart, CronSchedule, CronScheduleTransition,
    CronStatus,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{new_id, rowid};

/// SQLite 定时任务仓储实现。
#[derive(Clone)]
pub struct SqliteCronRepository {
    db: SqliteConn,
}

impl SqliteCronRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl CronRepository for SqliteCronRepository {
    fn create_schedule(
        &self,
        draft: CronDraft,
        max_active: u64,
    ) -> RepoFuture<'_, Result<Option<CronSchedule>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let session = entities::session::Entity::find_by_id(&draft.session_id)
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(draft.session_id.clone()))?;
            if session.project_id != draft.project_id {
                return Err(StoreError::InvalidData(
                    "定时任务所属项目与会话项目不一致".to_owned(),
                ));
            }
            let active = entities::cron_schedule::Entity::find()
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
                .count(&tx)
                .await?;
            if active >= max_active {
                tx.commit().await?;
                return Ok(None);
            }
            let schedule = schedule_from_draft(new_id(), draft);
            mappers::cron_schedule_to_model(&schedule)
                .insert(&tx)
                .await?;
            tx.commit().await?;
            Ok(Some(schedule))
        })
    }

    fn list_schedules(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<CronSchedule>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let models = entities::cron_schedule::Entity::find()
                .filter(entities::cron_schedule::Column::SessionId.eq(session_id))
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::cron_schedule_to_domain)
                .collect()
        })
    }

    fn get_schedule(&self, id: &str) -> RepoFuture<'_, Result<Option<CronSchedule>, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            entities::cron_schedule::Entity::find_by_id(id)
                .one(&db)
                .await?
                .map(mappers::cron_schedule_to_domain)
                .transpose()
        })
    }

    fn delete_schedule(
        &self,
        session_id: &str,
        id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let result = entities::cron_schedule::Entity::delete_many()
                .filter(entities::cron_schedule::Column::Id.eq(id))
                .filter(entities::cron_schedule::Column::SessionId.eq(session_id))
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }

    fn pause_schedule(
        &self,
        session_id: &str,
        id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let result = entities::cron_schedule::Entity::update_many()
                .col_expr(
                    entities::cron_schedule::Column::Status,
                    Expr::value(CronStatus::Paused.as_str()),
                )
                .col_expr(
                    entities::cron_schedule::Column::NextRunAtMs,
                    Expr::value(Option::<i64>::None),
                )
                .col_expr(
                    entities::cron_schedule::Column::UpdatedAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::cron_schedule::Column::Id.eq(id))
                .filter(entities::cron_schedule::Column::SessionId.eq(session_id))
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }

    fn resume_schedule(
        &self,
        session_id: &str,
        id: &str,
        next_run_at_ms: u64,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let result = entities::cron_schedule::Entity::update_many()
                .col_expr(
                    entities::cron_schedule::Column::Status,
                    Expr::value(CronStatus::Active.as_str()),
                )
                .col_expr(
                    entities::cron_schedule::Column::NextRunAtMs,
                    Expr::value(Some(mappers::to_i64(next_run_at_ms))),
                )
                .col_expr(
                    entities::cron_schedule::Column::UpdatedAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::cron_schedule::Column::Id.eq(id))
                .filter(entities::cron_schedule::Column::SessionId.eq(session_id))
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Paused.as_str()))
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }

    fn update_schedule(
        &self,
        schedule: &CronSchedule,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let schedule = schedule.clone();
        Box::pin(async move {
            let result = entities::cron_schedule::Entity::update_many()
                .col_expr(
                    entities::cron_schedule::Column::Name,
                    Expr::value(schedule.name.clone()),
                )
                .col_expr(
                    entities::cron_schedule::Column::CronExpression,
                    Expr::value(schedule.cron_expression.clone()),
                )
                .col_expr(
                    entities::cron_schedule::Column::Timezone,
                    Expr::value(schedule.timezone.clone()),
                )
                .col_expr(
                    entities::cron_schedule::Column::Prompt,
                    Expr::value(schedule.prompt.clone()),
                )
                .col_expr(
                    entities::cron_schedule::Column::Recurring,
                    Expr::value(schedule.recurring),
                )
                .col_expr(
                    entities::cron_schedule::Column::ExpiresAtMs,
                    Expr::value(schedule.expires_at_ms.map(mappers::to_i64)),
                )
                .col_expr(
                    entities::cron_schedule::Column::NextRunAtMs,
                    Expr::value(schedule.next_run_at_ms.map(mappers::to_i64)),
                )
                .col_expr(
                    entities::cron_schedule::Column::UpdatedAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::cron_schedule::Column::Id.eq(schedule.id.clone()))
                .filter(entities::cron_schedule::Column::SessionId.eq(schedule.session_id.clone()))
                .filter(entities::cron_schedule::Column::Status.ne(CronStatus::Done.as_str()))
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }

    fn count_active_schedules(&self) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            Ok(entities::cron_schedule::Entity::find()
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
                .count(&db)
                .await?)
        })
    }

    fn list_due_schedules(
        &self,
        now_ms: u64,
        limit: usize,
    ) -> RepoFuture<'_, Result<Vec<CronSchedule>, StoreError>> {
        let this = self.clone();
        Box::pin(async move { this.due_schedules(now_ms, limit).await })
    }

    fn next_scheduled_at_ms(&self) -> RepoFuture<'_, Result<Option<u64>, StoreError>> {
        let this = self.clone();
        Box::pin(async move { this.next_due_at_ms().await })
    }

    fn expire_schedules(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>> {
        let this = self.clone();
        Box::pin(async move { this.expire(now_ms).await })
    }

    fn claim_due(
        &self,
        transition: CronScheduleTransition,
        run: CronRunStart,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let this = self.clone();
        Box::pin(async move { this.claim(transition, run).await })
    }

    fn finish_run(&self, finish: CronRunFinish) -> RepoFuture<'_, Result<(), StoreError>> {
        let this = self.clone();
        Box::pin(async move { this.finish(finish).await })
    }

    fn mark_interrupted_runs(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>> {
        let this = self.clone();
        Box::pin(async move { this.mark_interrupted(now_ms).await })
    }

    fn list_runs(
        &self,
        schedule_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<CronRun>, StoreError>> {
        let this = self.clone();
        let schedule_id = schedule_id.to_owned();
        Box::pin(async move { this.runs(&schedule_id, limit).await })
    }
}

fn schedule_from_draft(id: String, draft: CronDraft) -> CronSchedule {
    CronSchedule {
        id,
        session_id: draft.session_id,
        project_id: draft.project_id,
        name: draft.name,
        cron_expression: draft.cron_expression,
        timezone: draft.timezone,
        prompt: draft.prompt,
        recurring: draft.recurring,
        status: CronStatus::Active,
        next_run_at_ms: draft.next_run_at_ms,
        expires_at_ms: draft.expires_at_ms,
        last_run_at_ms: None,
        last_outcome: None,
        last_error: None,
        run_count: 0,
        created_at_ms: draft.created_at_ms,
        updated_at_ms: draft.created_at_ms,
    }
}
