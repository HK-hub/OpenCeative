//! 默认 Cron 调度器：校验创建、CAS 认领、注入 turn、状态回写与过期处理。

mod commands;
mod controls;
mod execution;
mod support;

use std::sync::Arc;

use uuid::Uuid;

use crate::harness::clock::Clock;
use crate::harness::settings::SettingsProvider;

use super::calculator;
use super::error::CronError;
use super::ports::{CronFuture, CronScheduler};
use super::runtime::CronRuntime;
use super::types::{
    CronCreateRequest, CronOutcome, CronRunFinish, CronRunNowOutcome, CronRunStart, CronRunStatus,
    CronSchedule, CronScheduleTransition, CronStatus, CronTickReport, CronUpdateRequest,
    LATE_AFTER_MS,
};
use support::to_usize;

const MIN_WAKE_DELAY_MS: u64 = 1;

/// 默认定时任务调度器：SQLite 持久化 + 复用 `StateMachineAgentLoop` 执行注入 turn。
pub struct DefaultCronScheduler {
    runtime: CronRuntime,
    settings: Arc<dyn SettingsProvider>,
    clock: Arc<dyn Clock>,
    wake: Arc<tokio::sync::Notify>,
}

struct ClaimedCron {
    schedule: CronSchedule,
    run_id: String,
    scheduled_for_ms: u64,
    late: bool,
}

impl DefaultCronScheduler {
    /// 使用运行时端口、Harness 设置与注入时钟创建调度器。
    pub fn new(
        runtime: CronRuntime,
        settings: Arc<dyn SettingsProvider>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            runtime,
            settings,
            clock,
            wake: Arc::new(tokio::sync::Notify::new()),
        }
    }

    async fn claim_schedule(
        &self,
        schedule: CronSchedule,
        now_ms: u64,
        report: &mut CronTickReport,
    ) -> Result<Option<ClaimedCron>, CronError> {
        let Some(scheduled_for_ms) = schedule.next_run_at_ms else {
            return Ok(None);
        };
        let late = now_ms.saturating_sub(scheduled_for_ms) >= LATE_AFTER_MS;
        let (next_run_at_ms, next_status) = self.compute_next_state(&schedule, now_ms)?;
        let run_id = Uuid::new_v4().to_string();
        let transition = CronScheduleTransition {
            schedule_id: schedule.id.clone(),
            expected_next_run_at_ms: scheduled_for_ms,
            next_run_at_ms,
            next_status,
            now_ms,
        };
        let start = CronRunStart {
            id: run_id.clone(),
            schedule_id: schedule.id.clone(),
            scheduled_for_ms,
            started_at_ms: now_ms,
            late,
        };
        if !self
            .runtime
            .repositories
            .cron
            .claim_due(transition, start)
            .await?
        {
            return Ok(None);
        }
        report.claimed += 1;
        if !self.settings.snapshot().cron.catch_up && late {
            let finish = CronRunFinish {
                run_id,
                schedule_id: schedule.id.clone(),
                status: CronRunStatus::SkippedMissed,
                finished_at_ms: now_ms,
                turn_id: None,
                agent_run_id: None,
                error: None,
                outcome: CronOutcome::SkippedMissed,
            };
            self.record_finish(finish).await?;
            report.skipped_missed += 1;
            return Ok(None);
        }
        Ok(Some(ClaimedCron {
            schedule,
            run_id,
            scheduled_for_ms,
            late,
        }))
    }

    fn compute_next_state(
        &self,
        schedule: &CronSchedule,
        now_ms: u64,
    ) -> Result<(Option<u64>, CronStatus), CronError> {
        if !schedule.recurring {
            return Ok((None, CronStatus::Done));
        }
        let Some(next) =
            calculator::next_occurrence_ms(&schedule.cron_expression, &schedule.timezone, now_ms)?
        else {
            return Ok((None, CronStatus::Done));
        };
        if schedule.expires_at_ms.is_some_and(|expires| next > expires) {
            return Ok((None, CronStatus::Done));
        }
        Ok((Some(next), CronStatus::Active))
    }
}

impl CronScheduler for DefaultCronScheduler {
    fn create(
        &self,
        request: CronCreateRequest,
    ) -> CronFuture<'_, Result<CronSchedule, CronError>> {
        Box::pin(async move { commands::create(self, request).await })
    }

    fn list(&self, session_id: &str) -> CronFuture<'_, Result<Vec<CronSchedule>, CronError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { commands::list(self, &session_id).await })
    }

    fn delete(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<bool, CronError>> {
        let session_id = session_id.to_owned();
        let schedule_id = schedule_id.to_owned();
        Box::pin(async move { commands::delete(self, &session_id, &schedule_id).await })
    }

    fn pause(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<CronSchedule, CronError>> {
        controls::pause(self, session_id, schedule_id)
    }

    fn resume(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<CronSchedule, CronError>> {
        controls::resume(self, session_id, schedule_id)
    }

    fn update(
        &self,
        request: CronUpdateRequest,
    ) -> CronFuture<'_, Result<CronSchedule, CronError>> {
        Box::pin(async move {
            if !self.settings.snapshot().cron.enabled {
                return Err(CronError::Disabled);
            }
            controls::update(self, request).await
        })
    }

    fn run_now(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<CronRunNowOutcome, CronError>> {
        let session_id = session_id.to_owned();
        let schedule_id = schedule_id.to_owned();
        Box::pin(async move {
            if !self.settings.snapshot().cron.enabled {
                return Err(CronError::Disabled);
            }
            let schedules = self
                .runtime
                .repositories
                .cron
                .list_schedules(&session_id)
                .await?;
            let schedule = schedules
                .into_iter()
                .find(|schedule| schedule.id == schedule_id)
                .ok_or_else(|| CronError::NotFound(schedule_id.clone()))?;
            self.execute_now(schedule).await
        })
    }

    fn recover_interrupted(&self) -> CronFuture<'_, Result<u64, CronError>> {
        Box::pin(async move {
            let now = self.clock.now_ms();
            Ok(self
                .runtime
                .repositories
                .cron
                .mark_interrupted_runs(now)
                .await?)
        })
    }

    fn tick(&self) -> CronFuture<'_, Result<CronTickReport, CronError>> {
        Box::pin(async move {
            let settings = self.settings.snapshot();
            if !settings.cron.enabled {
                return Ok(CronTickReport::default());
            }
            let now = self.clock.now_ms();
            let mut report = CronTickReport {
                expired: to_usize(self.runtime.repositories.cron.expire_schedules(now).await?),
                ..CronTickReport::default()
            };
            let due = self
                .runtime
                .repositories
                .cron
                .list_due_schedules(now, settings.cron.max_concurrent)
                .await?;
            let mut claimed = Vec::new();
            for schedule in due {
                if let Some(task) = self.claim_schedule(schedule, now, &mut report).await? {
                    claimed.push(task);
                }
            }
            let outcomes = futures_util::future::join_all(
                claimed.into_iter().map(|task| self.run_claimed(task)),
            )
            .await;
            for outcome in outcomes {
                report.record(outcome?);
            }
            let check_now = self.clock.now_ms();
            report.has_more_due = !self
                .runtime
                .repositories
                .cron
                .list_due_schedules(check_now, 1)
                .await?
                .is_empty();
            Ok(report)
        })
    }

    fn next_wake_delay_ms(&self, max_delay_ms: u64) -> CronFuture<'_, Result<u64, CronError>> {
        let max_delay = max_delay_ms.max(MIN_WAKE_DELAY_MS);
        Box::pin(async move {
            if !self.settings.snapshot().cron.enabled {
                return Ok(max_delay);
            }
            let now = self.clock.now_ms();
            let Some(next) = self
                .runtime
                .repositories
                .cron
                .next_scheduled_at_ms()
                .await?
            else {
                return Ok(max_delay);
            };
            Ok(next
                .saturating_sub(now)
                .max(MIN_WAKE_DELAY_MS)
                .min(max_delay))
        })
    }

    fn wake_notify(&self) -> Option<Arc<tokio::sync::Notify>> {
        Some(Arc::clone(&self.wake))
    }
}
