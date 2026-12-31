//! 前台子代理执行：构建子循环、运行、结算 worktree 并返回快照/结果。

use tokio::sync::watch;

use crate::harness::clock::{Clock, SystemClock};

use super::super::child::{ChildRunOutcome, run_child};
use super::super::types::{SubagentError, SubagentOutcome, SubagentRequest, SubagentSnapshot};
use super::DefaultSubagentManager;
use super::support::{CompletionTiming, PreparedSpawn, completed_snapshot, model_unavailable};

impl DefaultSubagentManager {
    pub(super) async fn run_foreground(
        &self,
        prepared: &PreparedSpawn,
        request: &SubagentRequest,
        cancel: watch::Receiver<bool>,
    ) -> Result<SubagentOutcome, SubagentError> {
        let started_at_ms = SystemClock.now_ms();
        let loop_impl = self.build_loop_for(prepared);
        let outcome = run_child(
            &loop_impl,
            &prepared.child.id,
            request.prompt.clone(),
            cancel,
            prepared.model_policy.clone(),
            prepared.worktree_path(),
        )
        .await;
        let worktree = self
            .settle_isolation(&prepared.parent, prepared.worktree.as_ref())
            .await;
        let model_error = outcome
            .model_failure_code
            .as_ref()
            .map(|code| model_unavailable(prepared, code));
        let timing = CompletionTiming {
            started_at_ms,
            finished_at_ms: SystemClock.now_ms(),
        };
        let mut snapshot =
            completed_snapshot(prepared, &request.description, &outcome, timing, worktree);
        if let Some(error) = &model_error {
            snapshot.error = Some(error.to_string());
        }
        self.emit_completed(&snapshot, false).await?;
        foreground_outcome(snapshot, outcome, model_error)
    }
}

fn foreground_outcome(
    snapshot: SubagentSnapshot,
    outcome: ChildRunOutcome,
    model_error: Option<SubagentError>,
) -> Result<SubagentOutcome, SubagentError> {
    if outcome.cancelled {
        return Err(SubagentError::Cancelled {
            session_id: snapshot.session_id,
        });
    }
    if let Some(error) = model_error {
        return Err(error);
    }
    if let Some(reason) = outcome.error {
        return Err(SubagentError::Failed {
            session_id: snapshot.session_id,
            reason,
        });
    }
    Ok(SubagentOutcome {
        parent_session_id: snapshot.parent_session_id,
        session_id: snapshot.session_id,
        run_id: outcome.run_id,
        turn_id: outcome.turn_id,
        subagent_type: snapshot.subagent_type,
        final_response: snapshot.final_response.unwrap_or_default(),
        model_calls: outcome.model_calls,
        worktree: snapshot.worktree,
    })
}
