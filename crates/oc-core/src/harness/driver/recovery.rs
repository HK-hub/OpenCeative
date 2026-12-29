//! 崩溃恢复：将未完成 run 标记终止并追加失败事件，避免重放非幂等工具。

use std::sync::Arc;

use oc_protocol::EventKind;
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::repositories::{EventRepository, RunSnapshotRepository};
use crate::harness::clock::Clock;

use super::error::TurnError;
use super::types::{CrashRecoveryAction, RecoveredRun, RecoveryReport};

const RECOVERY_FAILURE_REASON: &str = "recovered_after_crash";

pub(super) async fn recover_incomplete(
    snapshots: Option<&Arc<dyn RunSnapshotRepository>>,
    events: Option<&Arc<dyn EventRepository>>,
    clock: &Arc<dyn Clock>,
) -> Result<RecoveryReport, TurnError> {
    let (Some(snapshots), Some(events)) = (snapshots, events) else {
        return Ok(RecoveryReport::default());
    };
    let incomplete = snapshots.list_incomplete().await?;
    let mut recovered = Vec::with_capacity(incomplete.len());
    let now = clock.now_ms();
    for snapshot in incomplete {
        record_recovery_event(events, &snapshot).await;
        snapshots
            .save(
                snapshot
                    .clone()
                    .finish(Some(RECOVERY_FAILURE_REASON.to_owned()), now),
            )
            .await?;
        recovered.push(RecoveredRun {
            run_id: snapshot.run_id,
            session_id: snapshot.session_id,
            turn_id: snapshot.turn_id,
            action: CrashRecoveryAction::MarkedTerminated,
        });
    }
    Ok(RecoveryReport { recovered })
}

async fn record_recovery_event(
    events: &Arc<dyn EventRepository>,
    snapshot: &crate::domain::models::RunSnapshot,
) {
    let payload = json!({
        event_payload::RUN_ID: snapshot.run_id,
        event_payload::TURN_ID: snapshot.turn_id,
        event_payload::REASON: RECOVERY_FAILURE_REASON,
        event_payload::MODEL_CALLS: snapshot.model_calls,
    });
    if let Err(error) = events
        .append_event(&snapshot.session_id, EventKind::TurnFailed, payload)
        .await
    {
        tracing::warn!(
            run_id = %snapshot.run_id,
            error = %error,
            "恢复未完成 run 时记录 TurnFailed 事件失败"
        );
    }
}
