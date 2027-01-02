//! 事件类型枚举与实体到协议事件映射。

use oc_protocol::{Event, EventKind};
use serde_json::Value;

use super::common::to_u64;
use crate::constants::event_kind;
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

pub(crate) fn event_kind_to_str(kind: EventKind) -> &'static str {
    match kind {
        EventKind::SessionCreated => event_kind::SESSION_CREATED,
        EventKind::SessionUpdated => event_kind::SESSION_UPDATED,
        EventKind::ControllerClaimed => event_kind::CONTROLLER_CLAIMED,
        EventKind::ControllerReleased => event_kind::CONTROLLER_RELEASED,
        EventKind::ControllerTransferred => event_kind::CONTROLLER_TRANSFERRED,
        EventKind::TurnStarted => event_kind::TURN_STARTED,
        EventKind::StepStarted => event_kind::STEP_STARTED,
        EventKind::StepEnded => event_kind::STEP_ENDED,
        EventKind::AssistantMessage => event_kind::ASSISTANT_MESSAGE,
        EventKind::ToolCallStarted => event_kind::TOOL_CALL_STARTED,
        EventKind::ToolCallCompleted => event_kind::TOOL_CALL_COMPLETED,
        EventKind::ApprovalRequested => event_kind::APPROVAL_REQUESTED,
        EventKind::ApprovalResolved => event_kind::APPROVAL_RESOLVED,
        EventKind::TurnCompleted => event_kind::TURN_COMPLETED,
        EventKind::TurnFailed => event_kind::TURN_FAILED,
        EventKind::TurnCancelled => event_kind::TURN_CANCELLED,
        EventKind::ContextCompacted => event_kind::CONTEXT_COMPACTED,
        EventKind::RecoveryAttempted => event_kind::RECOVERY_ATTEMPTED,
        EventKind::SubagentStarted => event_kind::SUBAGENT_STARTED,
        EventKind::SubagentCompleted => event_kind::SUBAGENT_COMPLETED,
        EventKind::TodoUpdated => event_kind::TODO_UPDATED,
        EventKind::QuestionRequested => event_kind::QUESTION_REQUESTED,
        EventKind::QuestionResolved => event_kind::QUESTION_RESOLVED,
        EventKind::GoalUpdated => event_kind::GOAL_UPDATED,
        EventKind::GoalCleared => event_kind::GOAL_CLEARED,
        EventKind::InboxEnqueued => event_kind::INBOX_ENQUEUED,
        EventKind::InboxUpdated => event_kind::INBOX_UPDATED,
        EventKind::InboxDelivered => event_kind::INBOX_DELIVERED,
        EventKind::InboxCancelled => event_kind::INBOX_CANCELLED,
        EventKind::InboxPaused => event_kind::INBOX_PAUSED,
        EventKind::InboxResumed => event_kind::INBOX_RESUMED,
        EventKind::CheckpointCreated => event_kind::CHECKPOINT_CREATED,
        EventKind::CheckpointRestored => event_kind::CHECKPOINT_RESTORED,
        EventKind::CheckpointDeleted => event_kind::CHECKPOINT_DELETED,
        EventKind::SessionArchived => event_kind::SESSION_ARCHIVED,
        EventKind::SessionDeleted => event_kind::SESSION_DELETED,
    }
}

pub(crate) fn parse_event_kind(value: &str) -> Option<EventKind> {
    match value {
        event_kind::SESSION_CREATED => Some(EventKind::SessionCreated),
        event_kind::SESSION_UPDATED => Some(EventKind::SessionUpdated),
        event_kind::CONTROLLER_CLAIMED => Some(EventKind::ControllerClaimed),
        event_kind::CONTROLLER_RELEASED => Some(EventKind::ControllerReleased),
        event_kind::CONTROLLER_TRANSFERRED => Some(EventKind::ControllerTransferred),
        event_kind::TURN_STARTED => Some(EventKind::TurnStarted),
        event_kind::STEP_STARTED => Some(EventKind::StepStarted),
        event_kind::STEP_ENDED => Some(EventKind::StepEnded),
        event_kind::ASSISTANT_MESSAGE => Some(EventKind::AssistantMessage),
        event_kind::TOOL_CALL_STARTED => Some(EventKind::ToolCallStarted),
        event_kind::TOOL_CALL_COMPLETED => Some(EventKind::ToolCallCompleted),
        event_kind::APPROVAL_REQUESTED => Some(EventKind::ApprovalRequested),
        event_kind::APPROVAL_RESOLVED => Some(EventKind::ApprovalResolved),
        event_kind::TURN_COMPLETED => Some(EventKind::TurnCompleted),
        event_kind::TURN_FAILED => Some(EventKind::TurnFailed),
        event_kind::TURN_CANCELLED => Some(EventKind::TurnCancelled),
        event_kind::CONTEXT_COMPACTED => Some(EventKind::ContextCompacted),
        event_kind::RECOVERY_ATTEMPTED => Some(EventKind::RecoveryAttempted),
        event_kind::SUBAGENT_STARTED => Some(EventKind::SubagentStarted),
        event_kind::SUBAGENT_COMPLETED => Some(EventKind::SubagentCompleted),
        event_kind::TODO_UPDATED => Some(EventKind::TodoUpdated),
        event_kind::QUESTION_REQUESTED => Some(EventKind::QuestionRequested),
        event_kind::QUESTION_RESOLVED => Some(EventKind::QuestionResolved),
        event_kind::GOAL_UPDATED => Some(EventKind::GoalUpdated),
        event_kind::GOAL_CLEARED => Some(EventKind::GoalCleared),
        event_kind::INBOX_ENQUEUED => Some(EventKind::InboxEnqueued),
        event_kind::INBOX_UPDATED => Some(EventKind::InboxUpdated),
        event_kind::INBOX_DELIVERED => Some(EventKind::InboxDelivered),
        event_kind::INBOX_CANCELLED => Some(EventKind::InboxCancelled),
        event_kind::INBOX_PAUSED => Some(EventKind::InboxPaused),
        event_kind::INBOX_RESUMED => Some(EventKind::InboxResumed),
        event_kind::CHECKPOINT_CREATED => Some(EventKind::CheckpointCreated),
        event_kind::CHECKPOINT_RESTORED => Some(EventKind::CheckpointRestored),
        event_kind::CHECKPOINT_DELETED => Some(EventKind::CheckpointDeleted),
        event_kind::SESSION_ARCHIVED => Some(EventKind::SessionArchived),
        event_kind::SESSION_DELETED => Some(EventKind::SessionDeleted),
        _ => None,
    }
}

pub(crate) fn event_to_domain(model: entities::event::Model) -> Result<Event, StoreError> {
    let kind = parse_event_kind(&model.kind)
        .ok_or_else(|| StoreError::InvalidData(format!("未知事件类型：{}", model.kind)))?;
    let payload: Value = serde_json::from_str(&model.payload_json)?;
    Ok(Event {
        seq: to_u64(model.seq),
        session_id: model.session_id,
        kind,
        payload,
        created_at_ms: to_u64(model.created_at_ms),
    })
}
