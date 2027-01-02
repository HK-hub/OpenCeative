//! 会话摘要投影：纯折叠规则、检查点元数据与重建报告。

use oc_protocol::{Event, EventKind, SessionSummary};

use crate::constants::{event_payload, event_status};
use crate::domain::error::StoreError;

/// 会话摘要投影的稳定名称。
pub const SESSION_SUMMARY_PROJECTION: &str = "session_summary";

/// 会话摘要投影状态版本；字段或折叠语义变化时必须递增以失效旧检查点。
pub const SESSION_SUMMARY_SCHEMA_VERSION: u32 = 2;

/// 会话摘要持久化检查点：读模型与生成它的状态版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummaryRecord {
    /// 生成该检查点时的投影状态版本。
    pub schema_version: u32,
    /// 会话摘要读模型。
    pub summary: SessionSummary,
}

/// 投影重建结果汇总。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProjectionRebuildReport {
    /// 重建的会话数量。
    pub sessions: u64,
    /// 重放的事件数量。
    pub events: u64,
}

impl ProjectionRebuildReport {
    /// 累加单个会话的重建结果；事件数取该会话的事件水位。
    pub fn add_session(&mut self, summary: &SessionSummary) {
        self.sessions = self.sessions.saturating_add(1);
        self.events = self.events.saturating_add(summary.last_event_seq);
    }
}

/// 构造空摘要；在 `SessionCreated` 事件折叠前只有会话标识。
pub fn initial_summary(session_id: &str) -> SessionSummary {
    SessionSummary {
        session_id: session_id.to_owned(),
        title: String::new(),
        cwd: String::new(),
        parent_session_id: None,
        controller_client_id: None,
        controller_lease_epoch: 0,
        last_event_seq: 0,
        turns_started: 0,
        turns_completed: 0,
        turns_failed: 0,
        turns_cancelled: 0,
        assistant_messages: 0,
        tool_calls_started: 0,
        tool_calls_completed: 0,
        tool_calls_failed: 0,
        approvals_requested: 0,
        approvals_resolved: 0,
        compactions: 0,
        recovery_attempts: 0,
        subagents_started: 0,
        subagents_completed: 0,
        created_at_ms: 0,
        updated_at_ms: 0,
        last_context_tokens: 0,
        input_tokens_total: 0,
        output_tokens_total: 0,
        cache_read_tokens_total: 0,
        cache_write_tokens_total: 0,
        last_model: None,
    }
}

/// 将一条事件折叠进会话摘要。
///
/// 序号不连续（跳号）返回 [`StoreError::ProjectionSequence`]，调用方必须从事件
/// 日志重建；重复应用同序号或更早事件为幂等空操作。
pub fn apply_event(summary: &mut SessionSummary, event: &Event) -> Result<(), StoreError> {
    if event.seq <= summary.last_event_seq {
        return Ok(());
    }
    let expected = summary.last_event_seq.saturating_add(1);
    if event.seq != expected {
        return Err(StoreError::ProjectionSequence {
            expected,
            found: event.seq,
        });
    }
    apply_kind(summary, event);
    if summary.created_at_ms == 0 {
        summary.created_at_ms = event.created_at_ms;
    }
    summary.last_event_seq = event.seq;
    summary.updated_at_ms = summary.updated_at_ms.max(event.created_at_ms);
    Ok(())
}

fn apply_kind(summary: &mut SessionSummary, event: &Event) {
    match event.kind {
        EventKind::SessionCreated => apply_session_created(summary, event),
        EventKind::SessionUpdated => apply_session_updated(summary, &event.payload),
        EventKind::ControllerClaimed => apply_controller_claimed(summary, &event.payload),
        EventKind::ControllerReleased => summary.controller_client_id = None,
        EventKind::ControllerTransferred => {
            apply_controller_transferred(summary, &event.payload);
        }
        EventKind::TurnStarted => increment(&mut summary.turns_started),
        EventKind::StepStarted => apply_step_started(summary, &event.payload),
        EventKind::StepEnded => apply_step_ended(summary, &event.payload),
        EventKind::AssistantMessage => increment(&mut summary.assistant_messages),
        EventKind::ToolCallStarted => increment(&mut summary.tool_calls_started),
        EventKind::ToolCallCompleted => apply_tool_completed(summary, &event.payload),
        EventKind::ApprovalRequested => increment(&mut summary.approvals_requested),
        EventKind::ApprovalResolved => increment(&mut summary.approvals_resolved),
        EventKind::TurnCompleted => increment(&mut summary.turns_completed),
        EventKind::TurnFailed => increment(&mut summary.turns_failed),
        EventKind::TurnCancelled => increment(&mut summary.turns_cancelled),
        EventKind::ContextCompacted => increment(&mut summary.compactions),
        EventKind::RecoveryAttempted => increment(&mut summary.recovery_attempts),
        EventKind::SubagentStarted => increment(&mut summary.subagents_started),
        EventKind::SubagentCompleted => increment(&mut summary.subagents_completed),
        EventKind::TodoUpdated => {}
        EventKind::QuestionRequested | EventKind::QuestionResolved => {}
        EventKind::GoalUpdated
        | EventKind::GoalCleared
        | EventKind::InboxEnqueued
        | EventKind::InboxUpdated
        | EventKind::InboxDelivered
        | EventKind::InboxCancelled
        | EventKind::InboxPaused
        | EventKind::InboxResumed
        | EventKind::CheckpointCreated
        | EventKind::CheckpointRestored
        | EventKind::CheckpointDeleted
        | EventKind::SessionArchived
        | EventKind::SessionDeleted => {}
    }
}

fn apply_session_created(summary: &mut SessionSummary, event: &Event) {
    if let Some(title) = payload_str(&event.payload, event_payload::TITLE) {
        summary.title = title.to_owned();
    }
    if let Some(cwd) = payload_str(&event.payload, event_payload::CWD) {
        summary.cwd = cwd.to_owned();
    }
    summary.parent_session_id =
        payload_str(&event.payload, event_payload::PARENT_SESSION_ID).map(str::to_owned);
    summary.created_at_ms = event.created_at_ms;
}

fn apply_session_updated(summary: &mut SessionSummary, payload: &serde_json::Value) {
    if let Some(title) = payload_str(payload, event_payload::TITLE) {
        summary.title = title.to_owned();
    }
}

fn apply_controller_claimed(summary: &mut SessionSummary, payload: &serde_json::Value) {
    summary.controller_client_id =
        payload_str(payload, event_payload::CLIENT_ID).map(str::to_owned);
    if let Some(epoch) = payload_u64(payload, event_payload::LEASE_EPOCH) {
        summary.controller_lease_epoch = epoch;
    }
}

fn apply_controller_transferred(summary: &mut SessionSummary, payload: &serde_json::Value) {
    summary.controller_client_id =
        payload_str(payload, event_payload::TO_CLIENT_ID).map(str::to_owned);
    if let Some(epoch) = payload_u64(payload, event_payload::LEASE_EPOCH) {
        summary.controller_lease_epoch = epoch;
    }
}

fn apply_tool_completed(summary: &mut SessionSummary, payload: &serde_json::Value) {
    increment(&mut summary.tool_calls_completed);
    let succeeded = payload_str(payload, event_payload::STATUS) == Some(event_status::OK);
    if !succeeded {
        increment(&mut summary.tool_calls_failed);
    }
}

fn apply_step_started(summary: &mut SessionSummary, payload: &serde_json::Value) {
    if let Some(model) = payload_str(payload, event_payload::MODEL)
        && !model.trim().is_empty()
    {
        summary.last_model = Some(model.to_owned());
    }
}

fn apply_step_ended(summary: &mut SessionSummary, payload: &serde_json::Value) {
    if let Some(input) = payload_u64(payload, event_payload::INPUT_TOKENS) {
        summary.last_context_tokens = input;
        summary.input_tokens_total = summary.input_tokens_total.saturating_add(input);
    }
    if let Some(output) = payload_u64(payload, event_payload::OUTPUT_TOKENS) {
        summary.output_tokens_total = summary.output_tokens_total.saturating_add(output);
    }
    if let Some(cache_read) = payload_u64(payload, event_payload::CACHE_READ_TOKENS) {
        summary.cache_read_tokens_total =
            summary.cache_read_tokens_total.saturating_add(cache_read);
    }
    if let Some(cache_write) = payload_u64(payload, event_payload::CACHE_WRITE_TOKENS) {
        summary.cache_write_tokens_total =
            summary.cache_write_tokens_total.saturating_add(cache_write);
    }
}

fn increment(counter: &mut u64) {
    *counter = counter.saturating_add(1);
}

fn payload_str<'a>(payload: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(serde_json::Value::as_str)
}

fn payload_u64(payload: &serde_json::Value, key: &str) -> Option<u64> {
    payload.get(key).and_then(serde_json::Value::as_u64)
}
