//! Cron 调度器命令子模块：创建、列表、删除与唤醒通知的固有实现。

use crate::harness::cron::{CronCreateRequest, CronDraft, CronError, CronSchedule, calculator};

use super::DefaultCronScheduler;
use super::support::{expiry_for, resolve_name, validate_prompt};

/// 创建定时任务：校验提示词/名称/cron/时区，计算首次触发时间并持久化。
pub(super) async fn create(
    scheduler: &DefaultCronScheduler,
    request: CronCreateRequest,
) -> Result<CronSchedule, CronError> {
    let settings = scheduler.settings.snapshot();
    if !settings.cron.enabled {
        return Err(CronError::Disabled);
    }
    validate_prompt(&request.prompt)?;
    let name = resolve_name(request.name.as_deref(), &request.prompt)?;
    let expression = request.cron.trim().to_owned();
    let (timezone, _) = calculator::resolve_timezone(request.timezone.as_deref())?;
    let now = scheduler.clock.now_ms();
    let next = calculator::next_occurrence_ms(&expression, &timezone, now)?.ok_or_else(|| {
        CronError::InvalidCron(format!(
            "表达式在可搜索范围内没有下一次触发时间：{expression}"
        ))
    })?;
    let session = scheduler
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
    let created = scheduler
        .runtime
        .repositories
        .cron
        .create_schedule(draft, max_active)
        .await?;
    let created = created.ok_or(CronError::TooManySchedules(settings.cron.max_schedules))?;
    scheduler.wake.notify_one();
    Ok(created)
}

/// 列出会话内的全部定时任务。
pub(super) async fn list(
    scheduler: &DefaultCronScheduler,
    session_id: &str,
) -> Result<Vec<CronSchedule>, CronError> {
    Ok(scheduler
        .runtime
        .repositories
        .cron
        .list_schedules(session_id)
        .await?)
}

/// 删除会话内的指定定时任务，成功时唤醒调度 worker 重算等待。
pub(super) async fn delete(
    scheduler: &DefaultCronScheduler,
    session_id: &str,
    schedule_id: &str,
) -> Result<bool, CronError> {
    let deleted = scheduler
        .runtime
        .repositories
        .cron
        .delete_schedule(session_id, schedule_id)
        .await?;
    if deleted {
        scheduler.wake.notify_one();
    }
    Ok(deleted)
}
