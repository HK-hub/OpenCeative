//! 工具执行与审批事件记录辅助函数。

use oc_protocol::{ApprovalDecision, EventKind};
use serde_json::{Value, json};

use crate::constants::event_payload;
use crate::harness::error::HarnessError;
use crate::harness::policy::risk_label;
use crate::harness::tool_executor::types::ToolExecutionRequest;

use super::approve::ApprovalDraft;
use super::constants::{
    APPROVAL_DECISION_ALLOW, APPROVAL_DECISION_ALLOW_ALWAYS, APPROVAL_DECISION_ALLOW_SESSION,
    APPROVAL_DECISION_DENY,
};
use super::deps::ToolExecutorDeps;

pub(super) async fn append_event(
    deps: &ToolExecutorDeps,
    session_id: &str,
    kind: EventKind,
    payload: Value,
) -> Result<(), HarnessError> {
    deps.events.append_event(session_id, kind, payload).await?;
    Ok(())
}

pub(super) async fn record_event_with_status(
    deps: &ToolExecutorDeps,
    request: &ToolExecutionRequest,
    kind: EventKind,
    status: &str,
) -> Result<(), HarnessError> {
    append_event(
        deps,
        &request.session_id,
        kind,
        json!({
            event_payload::RUN_ID: request.run_id,
            event_payload::TURN_ID: request.turn_id,
            event_payload::TOOL_CALL_ID: request.call.id,
            event_payload::TOOL_NAME: request.call.name,
            event_payload::STATUS: status,
        }),
    )
    .await
}

pub(super) async fn record_completed(
    deps: &ToolExecutorDeps,
    request: &ToolExecutionRequest,
    status: &str,
) -> Result<(), HarnessError> {
    record_event_with_status(deps, request, EventKind::ToolCallCompleted, status).await
}

pub(super) async fn record_approval_requested(
    deps: &ToolExecutorDeps,
    request: &ToolExecutionRequest,
    draft: &ApprovalDraft,
) -> Result<(), HarnessError> {
    append_event(
        deps,
        &draft.approval_session_id,
        EventKind::ApprovalRequested,
        {
            let mut payload = json!({
            event_payload::RUN_ID: request.run_id,
            event_payload::TURN_ID: request.turn_id,
            event_payload::APPROVAL_ID: draft.id.as_str(),
            event_payload::TOOL_CALL_ID: request.call.id,
            event_payload::TOOL_NAME: request.call.name,
            event_payload::RISK: risk_label(draft.risk),
            event_payload::SUMMARY: draft.summary.as_str(),
            event_payload::CALL_INDEX: request.call_index,
            event_payload::ARGUMENTS_DIGEST: draft.digest.as_str(),
            });
            if let Some(origin) = &draft.origin_session_id {
                payload[event_payload::ORIGIN_SESSION_ID] = json!(origin);
            }
            if let Some(label) = &draft.origin_label {
                payload[event_payload::ORIGIN_LABEL] = json!(label);
            }
            payload
        },
    )
    .await
}

pub(super) async fn record_approval_resolved(
    deps: &ToolExecutorDeps,
    request: &ToolExecutionRequest,
    approval_session_id: &str,
    approval_id: &str,
    decision_label: &str,
) -> Result<(), HarnessError> {
    append_event(
        deps,
        approval_session_id,
        EventKind::ApprovalResolved,
        json!({
            event_payload::RUN_ID: request.run_id,
            event_payload::TURN_ID: request.turn_id,
            event_payload::APPROVAL_ID: approval_id,
            event_payload::TOOL_CALL_ID: request.call.id,
            event_payload::DECISION: decision_label,
        }),
    )
    .await
}

pub(super) fn approval_decision_label(decision: ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::Allow => APPROVAL_DECISION_ALLOW,
        ApprovalDecision::AllowSession => APPROVAL_DECISION_ALLOW_SESSION,
        ApprovalDecision::AllowAlways => APPROVAL_DECISION_ALLOW_ALWAYS,
        ApprovalDecision::Deny => APPROVAL_DECISION_DENY,
    }
}
