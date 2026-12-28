//! Cron 调度与运行记录的实体↔领域双向映射。

use sea_orm::ActiveValue;

use crate::domain::error::StoreError;
use crate::harness::cron::{CronOutcome, CronRun, CronRunStatus, CronSchedule, CronStatus};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn cron_schedule_to_domain(
    model: entities::cron_schedule::Model,
) -> Result<CronSchedule, StoreError> {
    Ok(CronSchedule {
        id: model.id,
        session_id: model.session_id,
        project_id: model.project_id,
        name: model.name,
        cron_expression: model.cron_expression,
        timezone: model.timezone,
        prompt: model.prompt,
        recurring: model.recurring,
        status: CronStatus::parse(&model.status)
            .ok_or_else(|| invalid("定时任务状态", &model.status))?,
        next_run_at_ms: model.next_run_at_ms.map(to_u64),
        expires_at_ms: model.expires_at_ms.map(to_u64),
        last_run_at_ms: model.last_run_at_ms.map(to_u64),
        last_outcome: match model.last_outcome {
            Some(raw) => {
                Some(CronOutcome::parse(&raw).ok_or_else(|| invalid("定时任务最近结果", &raw))?)
            }
            None => None,
        },
        last_error: model.last_error,
        run_count: u32::try_from(model.run_count).map_err(|_| {
            StoreError::InvalidData(format!("定时任务运行次数无效：{}", model.run_count))
        })?,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn cron_schedule_to_model(
    schedule: &CronSchedule,
) -> entities::cron_schedule::ActiveModel {
    entities::cron_schedule::ActiveModel {
        id: ActiveValue::Set(schedule.id.clone()),
        session_id: ActiveValue::Set(schedule.session_id.clone()),
        project_id: ActiveValue::Set(schedule.project_id.clone()),
        name: ActiveValue::Set(schedule.name.clone()),
        cron_expression: ActiveValue::Set(schedule.cron_expression.clone()),
        timezone: ActiveValue::Set(schedule.timezone.clone()),
        prompt: ActiveValue::Set(schedule.prompt.clone()),
        recurring: ActiveValue::Set(schedule.recurring),
        status: ActiveValue::Set(schedule.status.as_str().to_owned()),
        next_run_at_ms: ActiveValue::Set(schedule.next_run_at_ms.map(to_i64)),
        expires_at_ms: ActiveValue::Set(schedule.expires_at_ms.map(to_i64)),
        last_run_at_ms: ActiveValue::Set(schedule.last_run_at_ms.map(to_i64)),
        last_outcome: ActiveValue::Set(
            schedule
                .last_outcome
                .map(|outcome| outcome.as_str().to_owned()),
        ),
        last_error: ActiveValue::Set(schedule.last_error.clone()),
        run_count: ActiveValue::Set(i64::from(schedule.run_count)),
        created_at_ms: ActiveValue::Set(to_i64(schedule.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(schedule.updated_at_ms)),
    }
}

pub(crate) fn cron_run_to_domain(model: entities::cron_run::Model) -> Result<CronRun, StoreError> {
    Ok(CronRun {
        id: model.id,
        schedule_id: model.schedule_id,
        scheduled_for_ms: to_u64(model.scheduled_for_ms),
        started_at_ms: to_u64(model.started_at_ms),
        finished_at_ms: model.finished_at_ms.map(to_u64),
        status: CronRunStatus::parse(&model.status)
            .ok_or_else(|| invalid("定时任务运行状态", &model.status))?,
        late: model.late,
        turn_id: model.turn_id,
        run_id: model.run_id,
        error: model.error,
    })
}

pub(crate) fn cron_run_to_model(run: &CronRun) -> entities::cron_run::ActiveModel {
    entities::cron_run::ActiveModel {
        id: ActiveValue::Set(run.id.clone()),
        schedule_id: ActiveValue::Set(run.schedule_id.clone()),
        scheduled_for_ms: ActiveValue::Set(to_i64(run.scheduled_for_ms)),
        started_at_ms: ActiveValue::Set(to_i64(run.started_at_ms)),
        finished_at_ms: ActiveValue::Set(run.finished_at_ms.map(to_i64)),
        status: ActiveValue::Set(run.status.as_str().to_owned()),
        late: ActiveValue::Set(run.late),
        turn_id: ActiveValue::Set(run.turn_id.clone()),
        run_id: ActiveValue::Set(run.run_id.clone()),
        error: ActiveValue::Set(run.error.clone()),
    }
}

fn invalid(kind: &str, value: &str) -> StoreError {
    StoreError::InvalidData(format!("{kind}无效：{value}"))
}
