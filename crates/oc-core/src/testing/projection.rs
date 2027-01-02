//! 白盒测试：SessionSummary 投影折叠规则、幂等、缺号与重建报告。

use oc_protocol::{Event, EventKind};
use serde_json::{Value, json};

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::projection::session_summary::{
    ProjectionRebuildReport, SESSION_SUMMARY_SCHEMA_VERSION, apply_event, initial_summary,
};

fn event(seq: u64, kind: EventKind, payload: Value, created_at_ms: u64) -> Event {
    Event {
        seq,
        session_id: "session-1".to_owned(),
        kind,
        payload,
        created_at_ms,
    }
}

fn fold(events: &[Event]) -> oc_protocol::SessionSummary {
    let mut summary = initial_summary("session-1");
    for event in events {
        apply_event(&mut summary, event).expect("连续事件应可折叠");
    }
    summary
}

#[test]
fn folds_every_event_kind_into_summary_counters() {
    let events = vec![
        event(
            1,
            EventKind::SessionCreated,
            json!({ event_payload::TITLE: "标题", event_payload::CWD: "/work" }),
            100,
        ),
        event(
            2,
            EventKind::ControllerClaimed,
            json!({ event_payload::CLIENT_ID: "client-1", event_payload::LEASE_EPOCH: 1 }),
            110,
        ),
        event(3, EventKind::TurnStarted, json!({}), 120),
        event(4, EventKind::ToolCallStarted, json!({}), 130),
        event(
            5,
            EventKind::ToolCallCompleted,
            json!({ event_payload::STATUS: "ok" }),
            140,
        ),
        event(
            6,
            EventKind::ToolCallCompleted,
            json!({ event_payload::STATUS: "error" }),
            150,
        ),
        event(7, EventKind::ApprovalRequested, json!({}), 160),
        event(8, EventKind::ApprovalResolved, json!({}), 170),
        event(9, EventKind::ContextCompacted, json!({}), 180),
        event(10, EventKind::RecoveryAttempted, json!({}), 190),
        event(11, EventKind::SubagentStarted, json!({}), 200),
        event(12, EventKind::SubagentCompleted, json!({}), 210),
        event(13, EventKind::AssistantMessage, json!({}), 220),
        event(14, EventKind::TurnCompleted, json!({}), 230),
        event(15, EventKind::TurnFailed, json!({}), 240),
        event(16, EventKind::TurnCancelled, json!({}), 250),
        event(
            17,
            EventKind::ControllerTransferred,
            json!({ event_payload::TO_CLIENT_ID: "client-2", event_payload::LEASE_EPOCH: 2 }),
            260,
        ),
        event(18, EventKind::ControllerReleased, json!({}), 270),
    ];

    let summary = fold(&events);
    assert_eq!(summary.session_id, "session-1");
    assert_eq!(summary.title, "标题");
    assert_eq!(summary.cwd, "/work");
    assert_eq!(summary.last_event_seq, 18);
    assert_eq!(summary.created_at_ms, 100);
    assert_eq!(summary.updated_at_ms, 270);
    assert_eq!(summary.controller_client_id, None);
    assert_eq!(summary.controller_lease_epoch, 2);
    assert_eq!(summary.turns_started, 1);
    assert_eq!(summary.turns_completed, 1);
    assert_eq!(summary.turns_failed, 1);
    assert_eq!(summary.turns_cancelled, 1);
    assert_eq!(summary.assistant_messages, 1);
    assert_eq!(summary.tool_calls_started, 1);
    assert_eq!(summary.tool_calls_completed, 2);
    assert_eq!(summary.tool_calls_failed, 1);
    assert_eq!(summary.approvals_requested, 1);
    assert_eq!(summary.approvals_resolved, 1);
    assert_eq!(summary.compactions, 1);
    assert_eq!(summary.recovery_attempts, 1);
    assert_eq!(summary.subagents_started, 1);
    assert_eq!(summary.subagents_completed, 1);
    assert_eq!(SESSION_SUMMARY_SCHEMA_VERSION, 2);
}

#[test]
fn folds_step_usage_cache_tokens_and_last_model() {
    let summary = fold(&[
        event(
            1,
            EventKind::StepStarted,
            json!({ event_payload::MODEL: "claude-sonnet" }),
            10,
        ),
        event(
            2,
            EventKind::StepEnded,
            json!({
                event_payload::INPUT_TOKENS: 1200,
                event_payload::OUTPUT_TOKENS: 300,
                event_payload::CACHE_READ_TOKENS: 200,
                event_payload::CACHE_WRITE_TOKENS: 50,
            }),
            20,
        ),
        event(
            3,
            EventKind::StepStarted,
            json!({ event_payload::MODEL: "claude-opus" }),
            30,
        ),
        event(
            4,
            EventKind::StepEnded,
            json!({
                event_payload::INPUT_TOKENS: 1800,
                event_payload::OUTPUT_TOKENS: 400,
                event_payload::CACHE_READ_TOKENS: 600,
                event_payload::CACHE_WRITE_TOKENS: 100,
            }),
            40,
        ),
    ]);
    assert_eq!(summary.last_context_tokens, 1800);
    assert_eq!(summary.input_tokens_total, 3000);
    assert_eq!(summary.output_tokens_total, 700);
    assert_eq!(summary.cache_read_tokens_total, 800);
    assert_eq!(summary.cache_write_tokens_total, 150);
    assert_eq!(summary.last_model.as_deref(), Some("claude-opus"));
}

#[test]
fn duplicate_or_older_event_is_idempotent() {
    let created = event(
        1,
        EventKind::SessionCreated,
        json!({ event_payload::TITLE: "t", event_payload::CWD: "/w" }),
        100,
    );
    let started = event(2, EventKind::TurnStarted, json!({}), 200);
    let mut summary = fold(&[created.clone(), started.clone()]);

    apply_event(&mut summary, &started).expect("重复事件应幂等");
    apply_event(&mut summary, &created).expect("更早事件应忽略");

    assert_eq!(summary.last_event_seq, 2);
    assert_eq!(summary.turns_started, 1);
    assert_eq!(summary.updated_at_ms, 200);
}

#[test]
fn sequence_gap_returns_projection_sequence_error() {
    let mut summary = initial_summary("session-1");
    let error = apply_event(
        &mut summary,
        &event(3, EventKind::TurnStarted, json!({}), 10),
    )
    .expect_err("跳号必须报错");
    assert!(matches!(
        error,
        StoreError::ProjectionSequence {
            expected: 1,
            found: 3
        }
    ));
    assert_eq!(summary.last_event_seq, 0);
}

#[test]
fn rebuild_report_accumulates_sessions_and_event_watermarks() {
    let mut report = ProjectionRebuildReport::default();
    let first = fold(&[
        event(
            1,
            EventKind::SessionCreated,
            json!({ event_payload::TITLE: "a", event_payload::CWD: "/a" }),
            1,
        ),
        event(2, EventKind::TurnStarted, json!({}), 2),
    ]);
    let second = fold(&[event(
        1,
        EventKind::SessionCreated,
        json!({ event_payload::TITLE: "b", event_payload::CWD: "/b" }),
        3,
    )]);
    report.add_session(&first);
    report.add_session(&second);
    assert_eq!(report.sessions, 2);
    assert_eq!(report.events, 3);
}

#[test]
fn subagent_session_created_records_parent_and_depth_payload() {
    let summary = fold(&[event(
        1,
        EventKind::SessionCreated,
        json!({
            event_payload::TITLE: "child",
            event_payload::CWD: "/w",
            event_payload::PARENT_SESSION_ID: "parent-1",
        }),
        42,
    )]);
    assert_eq!(summary.parent_session_id.as_deref(), Some("parent-1"));
    assert_eq!(summary.title, "child");
    assert_eq!(summary.created_at_ms, 42);
}
