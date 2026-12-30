//! Cron 任务暂停/恢复控制：状态校验、幂等语义与下一次触发时间重算。

use crate::harness::cron::{CronError, CronFuture, CronSchedule, CronStatus, calculator};

use super::DefaultCronScheduler;

pub(super) fn pause<'a>(
    scheduler: &'a DefaultCronScheduler,
    session_id: &str,
    schedule_id: &str,
) -> CronFuture<'a, Result<CronSchedule, CronError>> {
    let session_id = session_id.to_owned();
    let schedule_id = schedule_id.to_owned();
    Box::pin(async move {
        let schedule = scheduler.owned_schedule(&session_id, &schedule_id).await?;
        match schedule.status {
            CronStatus::Paused => Ok(schedule),
            CronStatus::Done => Err(CronError::InvalidState("已完成的任务不能暂停".to_owned())),
            CronStatus::Active => {
                let now = scheduler.clock.now_ms();
                let changed = scheduler
                    .runtime
                    .repositories
                    .cron
                    .pause_schedule(&session_id, &schedule_id, now)
                    .await?;
                let current = scheduler.reload_schedule(&schedule_id).await?;
                if changed || current.status == CronStatus::Paused {
                    Ok(current)
                } else {
                    Err(CronError::InvalidState(
                        "定时任务状态已变化，无法暂停".to_owned(),
                    ))
                }
            }
        }
    })
}

pub(super) fn resume<'a>(
    scheduler: &'a DefaultCronScheduler,
    session_id: &str,
    schedule_id: &str,
) -> CronFuture<'a, Result<CronSchedule, CronError>> {
    let session_id = session_id.to_owned();
    let schedule_id = schedule_id.to_owned();
    Box::pin(async move {
        let schedule = scheduler.owned_schedule(&session_id, &schedule_id).await?;
        match schedule.status {
            CronStatus::Active => Ok(schedule),
            CronStatus::Done => Err(CronError::InvalidState("已完成的任务不能恢复".to_owned())),
            CronStatus::Paused => {
                let now = scheduler.clock.now_ms();
                let next = calculator::next_occurrence_ms(
                    &schedule.cron_expression,
                    &schedule.timezone,
                    now,
                )?
                .ok_or_else(|| {
                    CronError::InvalidCron(format!(
                        "表达式在可搜索范围内没有下一次触发时间：{}",
                        schedule.cron_expression
                    ))
                })?;
                if schedule.expires_at_ms.is_some_and(|expires| next > expires) {
                    return Err(CronError::InvalidState("任务已过期，无法恢复".to_owned()));
                }
                let changed = scheduler
                    .runtime
                    .repositories
                    .cron
                    .resume_schedule(&session_id, &schedule_id, next, now)
                    .await?;
                let current = scheduler.reload_schedule(&schedule_id).await?;
                if changed || current.status == CronStatus::Active {
                    Ok(current)
                } else {
                    Err(CronError::InvalidState(
                        "定时任务状态已变化，无法恢复".to_owned(),
                    ))
                }
            }
        }
    })
}

impl DefaultCronScheduler {
    pub(super) async fn owned_schedule(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> Result<CronSchedule, CronError> {
        let schedules = self
            .runtime
            .repositories
            .cron
            .list_schedules(session_id)
            .await?;
        schedules
            .into_iter()
            .find(|schedule| schedule.id == schedule_id)
            .ok_or_else(|| CronError::NotFound(schedule_id.to_owned()))
    }

    pub(super) async fn reload_schedule(
        &self,
        schedule_id: &str,
    ) -> Result<CronSchedule, CronError> {
        self.runtime
            .repositories
            .cron
            .get_schedule(schedule_id)
            .await?
            .ok_or_else(|| CronError::NotFound(schedule_id.to_owned()))
    }
}
