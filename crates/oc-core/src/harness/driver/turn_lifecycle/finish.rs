//! Turn 收尾阶段：成功/取消/失败事件、快照、Stop Hook 与取消/失败语义。

use std::path::Path;

use oc_agent::AgentRun;
use oc_protocol::{EventKind, TurnResultStatus, TurnStartResult};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::repositories::InboxPauseReason;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;
use crate::harness::hooks::StopOutcome;
use crate::harness::inbox::pause_inbox_if_needed;
use crate::harness::telemetry::{SpanHandle, SpanStatus};

use super::super::state_machine::StateMachineAgentLoop;
use super::super::types::TurnMeta;

const CANCEL_SIGNAL: &str = "cancelled";
const TURN_CANCELLED_METRIC: &str = "turn.cancelled";
const TURN_FAILED_METRIC: &str = "turn.failed";
const TURN_BLOCKED_METRIC: &str = "turn.blocked";

impl StateMachineAgentLoop {
    pub(super) async fn finish_turn(
        &self,
        meta: TurnMeta<'_>,
        run: &mut AgentRun,
        result: Result<TurnStartResult, HarnessError>,
        cwd: &Path,
        span: Box<dyn SpanHandle>,
    ) -> Result<TurnStartResult, HarnessError> {
        match result {
            Ok(outcome) => {
                span.finish(SpanStatus::Ok);
                Ok(outcome)
            }
            Err(HarnessError::Cancelled) => self.finish_cancelled(meta, run, cwd, span).await,
            Err(error @ HarnessError::HookBlocked { .. }) => {
                let failure_code = error.failure_code();
                self.telemetry.counter(TURN_BLOCKED_METRIC, 1, &[]);
                span.finish(SpanStatus::Error(failure_code.to_owned()));
                Err(error)
            }
            Err(error) => self.finish_failed(meta, run, error, cwd, span).await,
        }
    }

    async fn finish_cancelled(
        &self,
        meta: TurnMeta<'_>,
        run: &mut AgentRun,
        cwd: &Path,
        span: Box<dyn SpanHandle>,
    ) -> Result<TurnStartResult, HarnessError> {
        let _ = run.cancel();
        let payload = json!({
            event_payload::RUN_ID: meta.run_id,
            event_payload::TURN_ID: meta.turn_id,
            event_payload::MODEL_CALLS: run.model_calls(),
        });
        let snapshot = self
            .build_snapshot(meta, run, Vec::new())
            .finish(Some(CANCEL_SIGNAL.to_owned()), self.clock.now_ms());
        let session_id = meta.session_id;
        let now = self.clock.now_ms();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos
                    .events
                    .append_event(session_id, EventKind::TurnCancelled, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                let _ = pause_inbox_if_needed(repos, session_id, InboxPauseReason::UserStop, now)
                    .await?;
                Ok(())
            },
        )
        .await?;
        self.telemetry.counter(TURN_CANCELLED_METRIC, 1, &[]);
        self.observe_stop_hooks(meta, cwd, StopOutcome::Cancelled, None)
            .await;
        span.finish(SpanStatus::Error(CANCEL_SIGNAL.to_owned()));
        Ok(TurnStartResult {
            run_id: meta.run_id.to_owned(),
            turn_id: meta.turn_id.to_owned(),
            status: TurnResultStatus::Cancelled,
            final_response: String::new(),
            model_calls: run.model_calls(),
        })
    }

    async fn finish_failed(
        &self,
        meta: TurnMeta<'_>,
        run: &mut AgentRun,
        error: HarnessError,
        cwd: &Path,
        span: Box<dyn SpanHandle>,
    ) -> Result<TurnStartResult, HarnessError> {
        let failure_code = error.failure_code();
        let payload = json!({
            event_payload::RUN_ID: meta.run_id,
            event_payload::TURN_ID: meta.turn_id,
            event_payload::REASON: failure_code,
            event_payload::MODEL_CALLS: run.model_calls(),
        });
        let snapshot = self
            .build_snapshot(meta, run, Vec::new())
            .finish(Some(failure_code.to_owned()), self.clock.now_ms());
        let session_id = meta.session_id;
        let now = self.clock.now_ms();
        let recorded = with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos
                    .events
                    .append_event(session_id, EventKind::TurnFailed, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                let _ = pause_inbox_if_needed(repos, session_id, InboxPauseReason::TurnFailed, now)
                    .await?;
                Ok(())
            },
        )
        .await;
        if let Err(record_error) = recorded {
            tracing::warn!(error = %record_error, "记录失败 turn 事件与快照失败");
        }
        self.telemetry
            .counter(TURN_FAILED_METRIC, 1, &[("reason", failure_code)]);
        self.observe_stop_hooks(meta, cwd, StopOutcome::Failed, None)
            .await;
        span.finish(SpanStatus::Error(failure_code.to_owned()));
        Err(error)
    }
}
