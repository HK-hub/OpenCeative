//! SQLite Cron 仓储：创建配额事务、CAS 认领、完成回写、过期与中断恢复。

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{CronRepository, RepoFuture};
use crate::harness::cron::{
    CronDraft, CronOutcome, CronRun, CronRunFinish, CronRunStart, CronRunStatus, CronSchedule,
    CronScheduleTransition, CronStatus,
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
        let db = self.db.clone();
        let limit = u64::try_from(limit.max(1)).unwrap_or(u64::MAX);
        Box::pin(async move {
            let models = entities::cron_schedule::Entity::find()
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
                .filter(entities::cron_schedule::Column::NextRunAtMs.lte(mappers::to_i64(now_ms)))
                .order_by_asc(entities::cron_schedule::Column::NextRunAtMs)
                .order_by_asc(entities::cron_schedule::Column::Id)
                .limit(limit)
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::cron_schedule_to_domain)
                .collect()
        })
    }

    fn next_scheduled_at_ms(&self) -> RepoFuture<'_, Result<Option<u64>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let model = entities::cron_schedule::Entity::find()
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
                .filter(entities::cron_schedule::Column::NextRunAtMs.is_not_null())
                .order_by_asc(entities::cron_schedule::Column::NextRunAtMs)
                .one(&db)
                .await?;
            Ok(model
                .and_then(|row| row.next_run_at_ms)
                .map(mappers::to_u64))
        })
    }

    fn expire_schedules(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let result = entities::cron_schedule::Entity::update_many()
                .col_expr(
                    entities::cron_schedule::Column::Status,
                    Expr::value(CronStatus::Done.as_str()),
                )
                .col_expr(
                    entities::cron_schedule::Column::NextRunAtMs,
                    Expr::value(Option::<i64>::None),
                )
                .col_expr(
                    entities::cron_schedule::Column::LastOutcome,
                    Expr::value(Some(CronOutcome::Expired.as_str())),
                )
                .col_expr(
                    entities::cron_schedule::Column::UpdatedAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
                .filter(entities::cron_schedule::Column::ExpiresAtMs.is_not_null())
                .filter(entities::cron_schedule::Column::ExpiresAtMs.lt(mappers::to_i64(now_ms)))
                .exec(&db)
                .await?;
            Ok(result.rows_affected)
        })
    }

    fn claim_due(
        &self,
        transition: CronScheduleTransition,
        run: CronRunStart,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let result = entities::cron_schedule::Entity::update_many()
                .col_expr(
                    entities::cron_schedule::Column::NextRunAtMs,
                    Expr::value(transition.next_run_at_ms.map(mappers::to_i64)),
                )
                .col_expr(
                    entities::cron_schedule::Column::Status,
                    Expr::value(transition.next_status.as_str()),
                )
                .col_expr(
                    entities::cron_schedule::Column::UpdatedAtMs,
                    Expr::value(mappers::to_i64(transition.now_ms)),
                )
                .filter(entities::cron_schedule::Column::Id.eq(&transition.schedule_id))
                .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
                .filter(
                    entities::cron_schedule::Column::NextRunAtMs
                        .eq(mappers::to_i64(transition.expected_next_run_at_ms)),
                )
                .exec(&tx)
                .await?;
            if result.rows_affected == 0 {
                tx.commit().await?;
                return Ok(false);
            }
            let running = CronRun {
                id: run.id,
                schedule_id: run.schedule_id,
                scheduled_for_ms: run.scheduled_for_ms,
                started_at_ms: run.started_at_ms,
                finished_at_ms: None,
                status: CronRunStatus::Running,
                late: run.late,
                turn_id: None,
                run_id: None,
                error: None,
            };
            mappers::cron_run_to_model(&running).insert(&tx).await?;
            tx.commit().await?;
            Ok(true)
        })
    }

    fn finish_run(&self, finish: CronRunFinish) -> RepoFuture<'_, Result<(), StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let run_model = entities::cron_run::Entity::find_by_id(&finish.run_id)
                .filter(entities::cron_run::Column::ScheduleId.eq(&finish.schedule_id))
                .one(&tx)
                .await?;
            if let Some(run_model) = run_model {
                let mut run: entities::cron_run::ActiveModel = run_model.into();
                run.status = ActiveValue::Set(finish.status.as_str().to_owned());
                run.finished_at_ms = ActiveValue::Set(Some(mappers::to_i64(finish.finished_at_ms)));
                run.turn_id = ActiveValue::Set(finish.turn_id.clone());
                run.run_id = ActiveValue::Set(finish.agent_run_id.clone());
                run.error = ActiveValue::Set(finish.error.clone());
                run.update(&tx).await?;
            }
            let schedule_model = entities::cron_schedule::Entity::find_by_id(&finish.schedule_id)
                .one(&tx)
                .await?;
            if let Some(schedule_model) = schedule_model {
                let previous_run_count = schedule_model.run_count;
                let mut schedule: entities::cron_schedule::ActiveModel = schedule_model.into();
                schedule.last_outcome = ActiveValue::Set(Some(finish.outcome.as_str().to_owned()));
                schedule.last_error = ActiveValue::Set(finish.error.clone());
                if finish.status.is_attempted_execution() {
                    schedule.last_run_at_ms =
                        ActiveValue::Set(Some(mappers::to_i64(finish.finished_at_ms)));
                    schedule.run_count = ActiveValue::Set(previous_run_count.saturating_add(1));
                }
                schedule.updated_at_ms = ActiveValue::Set(mappers::to_i64(finish.finished_at_ms));
                schedule.update(&tx).await?;
            }
            tx.commit().await?;
            Ok(())
        })
    }

    fn mark_interrupted_runs(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let result = entities::cron_run::Entity::update_many()
                .col_expr(
                    entities::cron_run::Column::Status,
                    Expr::value(CronRunStatus::Interrupted.as_str()),
                )
                .col_expr(
                    entities::cron_run::Column::FinishedAtMs,
                    Expr::value(Some(mappers::to_i64(now_ms))),
                )
                .filter(entities::cron_run::Column::Status.eq(CronRunStatus::Running.as_str()))
                .exec(&db)
                .await?;
            Ok(result.rows_affected)
        })
    }

    fn list_runs(
        &self,
        schedule_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<CronRun>, StoreError>> {
        let db = self.db.clone();
        let schedule_id = schedule_id.to_owned();
        let limit = u64::from(limit.max(1));
        Box::pin(async move {
            let models = entities::cron_run::Entity::find()
                .filter(entities::cron_run::Column::ScheduleId.eq(schedule_id))
                .order_by_desc(entities::cron_run::Column::StartedAtMs)
                .order_by_desc(rowid())
                .limit(limit)
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::cron_run_to_domain)
                .collect()
        })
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
