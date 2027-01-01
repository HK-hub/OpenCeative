//! SQLite Cron 运行子仓储：到期查询、CAS 认领、完成回写、过期与中断恢复。
//!
//! 这里的固有异步方法由 `cron/mod.rs` 的 `CronRepository` 实现做薄委托，
//! 以保持仓储实现按职责拆分且单文件不超限。

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::harness::cron::{
    CronOutcome, CronRun, CronRunFinish, CronRunStart, CronRunStatus, CronSchedule,
    CronScheduleTransition, CronStatus,
};
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::helpers::rowid;
use super::SqliteCronRepository;

impl SqliteCronRepository {
    /// 查询到期的活跃调度，按触发时间与 id 排序并限制批量大小。
    pub(super) async fn due_schedules(
        &self,
        now_ms: u64,
        limit: usize,
    ) -> Result<Vec<CronSchedule>, StoreError> {
        let db = self.db.clone();
        let limit = u64::try_from(limit.max(1)).unwrap_or(u64::MAX);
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
    }

    /// 返回最近一次活跃调度的触发时间（毫秒）。
    pub(super) async fn next_due_at_ms(&self) -> Result<Option<u64>, StoreError> {
        let db = self.db.clone();
        let model = entities::cron_schedule::Entity::find()
            .filter(entities::cron_schedule::Column::Status.eq(CronStatus::Active.as_str()))
            .filter(entities::cron_schedule::Column::NextRunAtMs.is_not_null())
            .order_by_asc(entities::cron_schedule::Column::NextRunAtMs)
            .one(&db)
            .await?;
        Ok(model
            .and_then(|row| row.next_run_at_ms)
            .map(mappers::to_u64))
    }

    /// 将已过期的活跃调度标记为 Done/Expired。
    pub(super) async fn expire(&self, now_ms: u64) -> Result<u64, StoreError> {
        let db = self.db.clone();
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
    }

    /// CAS 认领到期调度并插入 Running 运行记录；认领失败返回 false。
    pub(super) async fn claim(
        &self,
        transition: CronScheduleTransition,
        run: CronRunStart,
    ) -> Result<bool, StoreError> {
        let db = self.db.clone();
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
    }

    /// 在同一事务中回写运行记录与调度统计信息。
    pub(super) async fn finish(&self, finish: CronRunFinish) -> Result<(), StoreError> {
        let db = self.db.clone();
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
    }

    /// 将遗留的 Running 运行记录标记为 Interrupted。
    pub(super) async fn mark_interrupted(&self, now_ms: u64) -> Result<u64, StoreError> {
        let db = self.db.clone();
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
    }

    /// 列出指定调度的最近运行记录。
    pub(super) async fn runs(
        &self,
        schedule_id: &str,
        limit: u32,
    ) -> Result<Vec<CronRun>, StoreError> {
        let db = self.db.clone();
        let schedule_id = schedule_id.to_owned();
        let limit = u64::from(limit.max(1));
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
    }
}
