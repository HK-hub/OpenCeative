//! 崩溃恢复：将未完成 run 标记终止并追加失败事件，避免重放非幂等工具。

use std::collections::HashSet;
use std::sync::Arc;

use oc_protocol::EventKind;
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::{
    EventRepository, RunSnapshotRepository, UnitOfWorkFactory, with_unit_of_work,
};
use crate::harness::clock::Clock;

use super::error::TurnError;
use super::tool_recovery::synthetic_tool_result;
use super::types::{CrashRecoveryAction, RecoveredRun, RecoveryReport};

const RECOVERY_FAILURE_REASON: &str = "recovered_after_crash";

pub(super) async fn recover_incomplete(
    snapshots: Option<&Arc<dyn RunSnapshotRepository>>,
    events: Option<&Arc<dyn EventRepository>>,
    unit_of_work: Option<&Arc<dyn UnitOfWorkFactory>>,
    clock: &Arc<dyn Clock>,
) -> Result<RecoveryReport, TurnError> {
    let (Some(snapshots), Some(events)) = (snapshots, events) else {
        return Ok(RecoveryReport::default());
    };
    let incomplete = snapshots.list_incomplete().await?;
    let mut recovered = Vec::with_capacity(incomplete.len());
    let now = clock.now_ms();
    for snapshot in incomplete {
        let mut finished = snapshot.clone();
        if !snapshot.pending_tool_calls.is_empty()
            && let Some(unit_of_work) = unit_of_work
        {
            settle_pending_tools(unit_of_work, &snapshot, &mut finished, now).await?;
        } else {
            record_recovery_event(events, &snapshot).await;
            snapshots
                .save(finished.finish(Some(RECOVERY_FAILURE_REASON.to_owned()), now))
                .await?;
        }
        recovered.push(RecoveredRun {
            run_id: snapshot.run_id,
            session_id: snapshot.session_id,
            turn_id: snapshot.turn_id,
            action: CrashRecoveryAction::MarkedTerminated,
        });
    }
    Ok(RecoveryReport { recovered })
}

async fn settle_pending_tools(
    unit_of_work: &Arc<dyn UnitOfWorkFactory>,
    snapshot: &crate::domain::models::RunSnapshot,
    finished: &mut crate::domain::models::RunSnapshot,
    now: u64,
) -> Result<(), TurnError> {
    let session_id = snapshot.session_id.clone();
    let run_id = snapshot.run_id.clone();
    let turn_id = snapshot.turn_id.clone();
    let pending = snapshot.pending_tool_calls.clone();
    let payload = recovery_payload(snapshot);
    finished.pending_tool_calls.clear();
    let saved = finished
        .clone()
        .finish(Some(RECOVERY_FAILURE_REASON.to_owned()), now);
    with_unit_of_work(
        unit_of_work.as_ref(),
        async |repos| -> Result<(), TurnError> {
            // 待回答的问题组会在用户作答后补齐真实结果；若此时写入合成结果，
            // 会与问题恢复路径重复并丢失用户答案，因此必须跳过这些工具调用。
            let waiting_question_calls: HashSet<String> = repos
                .questions
                .list_pending(&session_id)
                .await?
                .into_iter()
                .filter(|record| record.run_id == snapshot.run_id)
                .map(|record| record.tool_call_id)
                .collect();
            for call in &pending {
                if waiting_question_calls.contains(&call.id) {
                    continue;
                }
                let (status, content) = synthetic_tool_result(true);
                repos
                    .messages
                    .append_message(MessageDraft::tool(
                        session_id.clone(),
                        content,
                        call.id.clone(),
                    ))
                    .await?;
                repos
                    .events
                    .append_event(
                        &session_id,
                        EventKind::ToolCallCompleted,
                        json!({
                            event_payload::RUN_ID: run_id,
                            event_payload::TURN_ID: turn_id,
                            event_payload::TOOL_CALL_ID: call.id,
                            event_payload::TOOL_NAME: call.name,
                            event_payload::STATUS: status,
                        }),
                    )
                    .await?;
            }
            repos
                .events
                .append_event(&session_id, EventKind::TurnFailed, payload)
                .await?;
            repos.run_snapshots.save(saved).await?;
            Ok(())
        },
    )
    .await
}

fn recovery_payload(snapshot: &crate::domain::models::RunSnapshot) -> serde_json::Value {
    json!({
        event_payload::RUN_ID: snapshot.run_id,
        event_payload::TURN_ID: snapshot.turn_id,
        event_payload::REASON: RECOVERY_FAILURE_REASON,
        event_payload::MODEL_CALLS: snapshot.model_calls,
    })
}

async fn record_recovery_event(
    events: &Arc<dyn EventRepository>,
    snapshot: &crate::domain::models::RunSnapshot,
) {
    let payload = recovery_payload(snapshot);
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
