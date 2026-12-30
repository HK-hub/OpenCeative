//! 默认 Cron 调度器：校验创建、CAS 认领、注入 turn、状态回写与过期处理。

mod controls;
mod execution;

use std::sync::Arc;

use uuid::Uuid;

use crate::harness::clock::Clock;
use crate::harness::settings::SettingsProvider;

use super::calculator;
use super::error::CronError;
use super::ports::{CronFuture, CronScheduler};
use super::runtime::CronRuntime;
use super::types::{
    CronCreateRequest, CronDraft, CronOutcome, CronRunFinish, CronRunNowOutcome, CronRunStart,
    CronRunStatus, CronSchedule, CronScheduleTransition, CronStatus, CronTickReport,
    DEFAULT_CRON_NAME, DEFAULT_CRON_NAME_CHARS, LATE_AFTER_MS, MAX_CRON_NAME_CHARS,
    MAX_CRON_PROMPT_CHARS,
};

const MS_PER_DAY: u64 = 86_400_000;
const MIN_WAKE_DELAY_MS: u64 = 1;

/// 默认定时任务调度器：SQLite 持久化 + 复用 `StateMachineAgentLoop` 执行注入 turn。
pub struct DefaultCronScheduler {
    runtime: CronRuntime,
    settings: Arc<dyn SettingsProvider>,
    clock: Arc<dyn Clock>,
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
        Box::pin(async move {
            let settings = self.settings.snapshot();
            if !settings.cron.enabled {
                return Err(CronError::Disabled);
            }
            validate_prompt(&request.prompt)?;
            let name = resolve_name(request.name.as_deref(), &request.prompt)?;
            let expression = request.cron.trim().to_owned();
            let (timezone, _) = calculator::resolve_timezone(request.timezone.as_deref())?;
            let now = self.clock.now_ms();
            let next =
                calculator::next_occurrence_ms(&expression, &timezone, now)?.ok_or_else(|| {
                    CronError::InvalidCron(format!(
                        "表达式在可搜索范围内没有下一次触发时间：{expression}"
                    ))
                })?;
            let session = self
                .runtime
                .repositories
                .sessions
                .get_session(&request.session_id)
                .await?
                .ok_or_else(|| CronError::SessionNotFound(request.session_id.clone()))?;
            let expires_at_ms = expiry_for(request.recurring, settings.cron.max_age_days, now);
            let draft = CronDraft {
                session_id: request.session_id,
                project_id: session.project_id,
                name,
                cron_expression: expression,
                timezone,
                prompt: request.prompt,
                recurring: request.recurring,
                next_run_at_ms: Some(next),
                expires_at_ms,
                created_at_ms: now,
            };
            let max_active = u64::try_from(settings.cron.max_schedules).unwrap_or(u64::MAX);
            let created = self
                .runtime
                .repositories
                .cron
                .create_schedule(draft, max_active)
                .await?;
            created.ok_or(CronError::TooManySchedules(settings.cron.max_schedules))
        })
    }

    fn list(&self, session_id: &str) -> CronFuture<'_, Result<Vec<CronSchedule>, CronError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move {
            Ok(self
                .runtime
                .repositories
                .cron
                .list_schedules(&session_id)
                .await?)
        })
    }

    fn delete(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> CronFuture<'_, Result<bool, CronError>> {
        let session_id = session_id.to_owned();
        let schedule_id = schedule_id.to_owned();
        Box::pin(async move {
            Ok(self
                .runtime
                .repositories
                .cron
                .delete_schedule(&session_id, &schedule_id)
                .await?)
        })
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
}

fn validate_prompt(prompt: &str) -> Result<(), CronError> {
    if prompt.trim().is_empty() {
        return Err(CronError::InvalidPrompt("提示词不能为空".to_owned()));
    }
    if prompt.chars().count() > MAX_CRON_PROMPT_CHARS {
        return Err(CronError::InvalidPrompt(format!(
            "提示词不能超过 {MAX_CRON_PROMPT_CHARS} 个字符"
        )));
    }
    if prompt.contains('\0') {
        return Err(CronError::InvalidPrompt(
            "提示词不能包含 NUL 字符".to_owned(),
        ));
    }
    Ok(())
}

fn resolve_name(requested: Option<&str>, prompt: &str) -> Result<String, CronError> {
    if let Some(raw) = requested {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CronError::InvalidName("名称不能为空".to_owned()));
        }
        if trimmed.chars().count() > MAX_CRON_NAME_CHARS {
            return Err(CronError::InvalidName(format!(
                "名称不能超过 {MAX_CRON_NAME_CHARS} 个字符"
            )));
        }
        return Ok(trimmed.to_owned());
    }
    let derived: String = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(DEFAULT_CRON_NAME_CHARS).collect())
        .unwrap_or_default();
    if derived.is_empty() {
        Ok(DEFAULT_CRON_NAME.to_owned())
    } else {
        Ok(derived)
    }
}

fn expiry_for(recurring: bool, max_age_days: u32, now_ms: u64) -> Option<u64> {
    if !recurring || max_age_days == 0 {
        return None;
    }
    let duration = u64::from(max_age_days).saturating_mul(MS_PER_DAY);
    Some(now_ms.saturating_add(duration))
}

fn to_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
