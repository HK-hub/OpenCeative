//! 调度器执行子模块：认领后的 turn 注入、结果分类与运行记录回写。

use oc_protocol::{MessageRole, TurnResultStatus, TurnStartResult};

use crate::domain::models::MessageDraft;
use crate::domain::repositories::WakeSource;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookScope, NotificationPayload};
use crate::harness::session_runner::SessionTurnPermit;

use super::super::error::CronError;
use super::super::message;
use super::super::types::{
    CronOutcome, CronRunFinish, CronRunNowOutcome, CronRunStatus, CronSchedule,
    MAX_CRON_ERROR_CHARS,
};
use super::{ClaimedCron, DefaultCronScheduler};

const ERROR_TRUNCATED_SUFFIX: &str = "...";

impl DefaultCronScheduler {
    pub(super) async fn execute_now(
        &self,
        schedule: CronSchedule,
    ) -> Result<CronRunNowOutcome, CronError> {
        let session_id = schedule.session_id.clone();
        let permit = match self
            .runtime
            .session_runner
            .try_start(&session_id, WakeSource::Cron)
        {
            Ok(Some(permit)) => permit,
            Ok(None) => {
                return Ok(CronRunNowOutcome {
                    status: CronRunStatus::SkippedBusy,
                    turn_id: None,
                    run_id: None,
                    error: None,
                });
            }
            Err(error) => {
                return Ok(CronRunNowOutcome {
                    status: CronRunStatus::Failed,
                    turn_id: None,
                    run_id: None,
                    error: Some(truncate_error(&error.to_string())),
                });
            }
        };
        let now = self.clock.now_ms();
        let task = ClaimedCron {
            schedule,
            run_id: String::new(),
            scheduled_for_ms: now,
            late: false,
        };
        let result = self.drive_claimed_turn(&task, &session_id, permit).await;
        let (status, _outcome, turn_id, run_id, error) = classify_turn_result(result);
        Ok(CronRunNowOutcome {
            status,
            turn_id,
            run_id,
            error,
        })
    }

    pub(super) async fn run_claimed(&self, task: ClaimedCron) -> Result<CronRunStatus, CronError> {
        let session_id = task.schedule.session_id.clone();
        let permit = match self
            .runtime
            .session_runner
            .try_start(&session_id, WakeSource::Cron)
        {
            Ok(Some(permit)) => permit,
            Ok(None) => {
                return self
                    .finish_start_error(&task, HarnessError::ActiveTurnExists)
                    .await;
            }
            Err(error) => return self.finish_start_error(&task, error).await,
        };
        let result = self.drive_claimed_turn(&task, &session_id, permit).await;
        let (status, outcome, turn_id, agent_run_id, error) = classify_turn_result(result);
        self.record_finish(CronRunFinish {
            run_id: task.run_id,
            schedule_id: task.schedule.id.clone(),
            status,
            finished_at_ms: self.clock.now_ms(),
            turn_id,
            agent_run_id,
            error,
            outcome,
        })
        .await?;
        Ok(status)
    }

    async fn drive_claimed_turn(
        &self,
        task: &ClaimedCron,
        session_id: &str,
        permit: SessionTurnPermit,
    ) -> Result<TurnStartResult, HarnessError> {
        let injected = message::format_scheduled_task_message(
            &task.schedule,
            task.scheduled_for_ms,
            self.clock.now_ms(),
            task.late,
        );
        let session = self
            .runtime
            .repositories
            .sessions
            .get_session(session_id)
            .await
            .ok()
            .flatten();
        let cwd = session
            .as_ref()
            .map(|session| session.cwd.clone())
            .unwrap_or_default();
        let model = self.settings.snapshot().default_model.clone();
        let scope = match &session {
            Some(session) => HookScope::for_session(
                session,
                self.runtime.session_runner.provider().as_ref(),
                "",
                "",
                std::path::Path::new(&cwd),
                Some(&model),
            ),
            None => HookScope::new(session_id, "", "", cwd),
        };
        let payload =
            NotificationPayload::new("cron", injected.clone(), Some(session_id.to_owned()));
        let _ = self
            .runtime
            .session_runner
            .hooks()
            .evaluate_async(&HookContext::notification(scope, payload))
            .await;
        self.runtime
            .repositories
            .messages
            .append_message(MessageDraft::text(session_id, MessageRole::User, injected))
            .await?;
        permit.run_injected().await
    }

    async fn finish_start_error(
        &self,
        task: &ClaimedCron,
        error: HarnessError,
    ) -> Result<CronRunStatus, CronError> {
        let (status, outcome, error_text) = match error {
            HarnessError::ActiveTurnExists => {
                (CronRunStatus::SkippedBusy, CronOutcome::SkippedBusy, None)
            }
            other => (
                CronRunStatus::Failed,
                CronOutcome::Failed,
                Some(truncate_error(&other.to_string())),
            ),
        };
        self.record_finish(CronRunFinish {
            run_id: task.run_id.clone(),
            schedule_id: task.schedule.id.clone(),
            status,
            finished_at_ms: self.clock.now_ms(),
            turn_id: None,
            agent_run_id: None,
            error: error_text,
            outcome,
        })
        .await?;
        Ok(status)
    }

    pub(super) async fn record_finish(&self, finish: CronRunFinish) -> Result<(), CronError> {
        self.runtime.repositories.cron.finish_run(finish).await?;
        Ok(())
    }
}

fn classify_turn_result(
    result: Result<TurnStartResult, HarnessError>,
) -> (
    CronRunStatus,
    CronOutcome,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    match result {
        Ok(turn) if turn.status == TurnResultStatus::Completed => (
            CronRunStatus::Succeeded,
            CronOutcome::Succeeded,
            Some(turn.turn_id),
            Some(turn.run_id),
            None,
        ),
        Ok(turn) => (
            CronRunStatus::Cancelled,
            CronOutcome::Cancelled,
            Some(turn.turn_id),
            Some(turn.run_id),
            None,
        ),
        Err(HarnessError::Cancelled) => (
            CronRunStatus::Cancelled,
            CronOutcome::Cancelled,
            None,
            None,
            None,
        ),
        Err(error) => (
            CronRunStatus::Failed,
            CronOutcome::Failed,
            None,
            None,
            Some(truncate_error(&error.to_string())),
        ),
    }
}

fn truncate_error(text: &str) -> String {
    if text.chars().count() <= MAX_CRON_ERROR_CHARS {
        return text.to_owned();
    }
    let keep = MAX_CRON_ERROR_CHARS.saturating_sub(ERROR_TRUNCATED_SUFFIX.len());
    let mut truncated: String = text.chars().take(keep).collect();
    truncated.push_str(ERROR_TRUNCATED_SUFFIX);
    truncated
}
