//! 共享会话投影 reducer 测试：流式合并、复位、去重、desync 与快照重建。

use oc_client::{ClientEvent, ProjectionDirty, SessionProjection, ToolCallStatus, TranscriptItem};
use oc_protocol::{
    Event, EventKind, MessageAttachment, MessageNode, MessageRole, Session, TransientEvent,
    TransientEventNotification,
};
use serde_json::json;

const SESSION_ID: &str = "session-1";

fn session() -> Session {
    Session {
        id: SESSION_ID.to_owned(),
        project_id: "project-1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "旧标题".to_owned(),
        cwd: "/workspace".to_owned(),
        additional_dirs: Vec::new(),
        worktree: None,
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        forked_from_session_id: None,
        forked_from_message_id: None,
        forked_at_ms: None,
        created_at_ms: 1,
        updated_at_ms: 1,
    }
}

fn event(seq: u64, kind: EventKind, payload: serde_json::Value) -> ClientEvent {
    ClientEvent::Persistent(Event {
        seq,
        session_id: SESSION_ID.to_owned(),
        kind,
        payload,
        created_at_ms: seq,
    })
}

fn delta(seq: u64, turn_id: &str, event: TransientEvent) -> ClientEvent {
    ClientEvent::Delta(TransientEventNotification {
        session_id: SESSION_ID.to_owned(),
        run_id: "run-1".to_owned(),
        turn_id: turn_id.to_owned(),
        seq,
        event,
    })
}

fn text_delta(seq: u64, turn_id: &str, value: &str) -> ClientEvent {
    delta(
        seq,
        turn_id,
        TransientEvent::ModelTextDelta {
            delta: value.to_owned(),
        },
    )
}

#[test]
fn streaming_deltas_merge_then_reset_and_persist() {
    let mut projection = SessionProjection::new();
    projection.rebuild_from_snapshot(session(), &[], Vec::new(), Vec::new(), 0);

    assert!(
        projection
            .apply(event(
                1,
                EventKind::TurnStarted,
                json!({"run_id": "run-1", "turn_id": "turn-1"})
            ))
            .streaming
    );
    let dirty = projection.apply(text_delta(1, "turn-1", "草稿"));
    assert!(dirty.streaming);
    assert_eq!(projection.streaming.text, "草稿");

    let reset = projection.apply(delta(
        2,
        "turn-1",
        TransientEvent::StreamReset {
            reason: "request_finish_retry".to_owned(),
        },
    ));
    assert!(reset.streaming);
    assert!(projection.streaming.is_empty());

    projection.apply(text_delta(1, "turn-2", "最终"));
    assert_eq!(projection.streaming.text, "最终");
    projection.apply(event(
        2,
        EventKind::AssistantMessage,
        json!({"run_id": "run-1", "turn_id": "turn-2", "content": "最终答复"}),
    ));
    assert!(projection.streaming.is_empty());
    assert!(matches!(
        projection.transcript.last(),
        Some(TranscriptItem::Assistant { content, .. }) if content == "最终答复"
    ));
    projection.apply(event(
        3,
        EventKind::TurnCompleted,
        json!({"run_id": "run-1", "turn_id": "turn-2", "content": "最终答复", "model_calls": 1}),
    ));
    assert!(!projection.is_turn_active());
}

#[test]
fn duplicate_sequences_are_ignored_and_tool_cards_update() {
    let mut projection = SessionProjection::new();
    projection.rebuild_from_snapshot(session(), &[], Vec::new(), Vec::new(), 0);
    projection.apply(event(
        1,
        EventKind::TurnStarted,
        json!({"run_id": "run-1", "turn_id": "turn-1"}),
    ));
    projection.apply(delta(
        1,
        "turn-1",
        TransientEvent::ToolCallDelta {
            index: 0,
            call_id: "call-1".to_owned(),
            delta: "{\"path\":\"src/main.rs\"}".to_owned(),
        },
    ));
    projection.apply(event(
        2,
        EventKind::ToolCallStarted,
        json!({"tool_call_id": "call-1", "tool_name": "read_file", "status": "ok"}),
    ));
    let dirty = projection.apply(event(
        3,
        EventKind::ToolCallCompleted,
        json!({"tool_call_id": "call-1", "tool_name": "read_file", "status": "ok"}),
    ));
    assert!(dirty.transcript);
    let tool = projection
        .transcript
        .iter()
        .find_map(|item| match item {
            TranscriptItem::Tool {
                call_id,
                name,
                arguments,
                status,
                ..
            } if call_id == "call-1" => Some((name.as_str(), arguments.as_str(), *status)),
            _ => None,
        })
        .expect("工具卡片");
    assert_eq!(tool.0, "read_file");
    assert_eq!(tool.1, "{\"path\":\"src/main.rs\"}");
    assert_eq!(tool.2, ToolCallStatus::Completed);

    let duplicate = projection.apply(event(
        3,
        EventKind::ToolCallCompleted,
        json!({"tool_call_id": "call-1", "tool_name": "read_file", "status": "error"}),
    ));
    assert_eq!(duplicate, ProjectionDirty::default());
}

#[test]
fn desync_clears_draft_and_marks_resync() {
    let mut projection = SessionProjection::new();
    projection.rebuild_from_snapshot(session(), &[], Vec::new(), Vec::new(), 4);
    projection.apply(text_delta(1, "turn-1", "半截"));
    let dirty = projection.apply(ClientEvent::Desync {
        session_id: SESSION_ID.to_owned(),
        after_seq: 4,
    });
    assert!(dirty.resync);
    assert!(dirty.streaming);
    assert!(projection.streaming.is_empty());
    assert!(!projection.is_turn_active());
}

#[test]
fn session_updated_and_interaction_events_set_dirty_flags() {
    let mut projection = SessionProjection::new();
    projection.rebuild_from_snapshot(session(), &[], Vec::new(), Vec::new(), 0);
    let dirty = projection.apply(event(
        1,
        EventKind::SessionUpdated,
        json!({
            "title": "新标题",
            "mode": "work",
            "agent_profile": "architect",
            "additional_dirs": ["/workspace/extra"]
        }),
    ));
    assert!(dirty.session);
    let updated = projection.session.as_ref().expect("会话");
    assert_eq!(updated.title, "新标题");
    assert_eq!(updated.mode, "work");
    assert_eq!(updated.agent_profile.as_deref(), Some("architect"));
    assert_eq!(updated.additional_dirs, vec!["/workspace/extra".to_owned()]);

    assert!(
        projection
            .apply(event(2, EventKind::ApprovalRequested, json!({})))
            .approvals
    );
    assert!(
        projection
            .apply(event(3, EventKind::QuestionRequested, json!({})))
            .questions
    );
    assert!(
        projection
            .apply(event(4, EventKind::InboxEnqueued, json!({})))
            .inbox
    );
}

#[test]
fn snapshot_rebuild_maps_messages_and_tool_results() {
    let attachment = MessageAttachment {
        kind: oc_protocol::MessageAttachmentKind::Image,
        name: Some("shot.png".to_owned()),
        mime_type: "image/png".to_owned(),
        data_base64: Some("AAAA".to_owned()),
        url: None,
    };
    let messages = vec![
        MessageNode {
            id: "m1".to_owned(),
            session_id: SESSION_ID.to_owned(),
            parent_id: None,
            role: MessageRole::User,
            content: "读文件".to_owned(),
            attachments: vec![attachment],
            reasoning: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            created_at_ms: 1,
        },
        MessageNode {
            id: "m2".to_owned(),
            session_id: SESSION_ID.to_owned(),
            parent_id: Some("m1".to_owned()),
            role: MessageRole::Assistant,
            content: String::new(),
            attachments: Vec::new(),
            reasoning: Vec::new(),
            tool_calls: vec![oc_protocol::ToolCallSpec {
                id: "call-1".to_owned(),
                name: "read_file".to_owned(),
                arguments: "{\"path\":\"a.txt\"}".to_owned(),
            }],
            tool_call_id: None,
            created_at_ms: 2,
        },
        MessageNode {
            id: "m3".to_owned(),
            session_id: SESSION_ID.to_owned(),
            parent_id: Some("m2".to_owned()),
            role: MessageRole::Tool,
            content: "hello".to_owned(),
            attachments: Vec::new(),
            reasoning: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: Some("call-1".to_owned()),
            created_at_ms: 3,
        },
        MessageNode {
            id: "m4".to_owned(),
            session_id: SESSION_ID.to_owned(),
            parent_id: Some("m3".to_owned()),
            role: MessageRole::Assistant,
            content: "完成".to_owned(),
            attachments: Vec::new(),
            reasoning: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            created_at_ms: 4,
        },
    ];
    let mut projection = SessionProjection::new();
    projection.rebuild_from_snapshot(session(), &messages, Vec::new(), Vec::new(), 9);
    assert_eq!(projection.transcript.len(), 3);
    assert!(matches!(
        &projection.transcript[0],
        TranscriptItem::User { attachments, .. } if attachments.len() == 1
    ));
    assert!(matches!(
        &projection.transcript[1],
        TranscriptItem::Tool {
            call_id, status: ToolCallStatus::Completed, result: Some(content), ..
        } if call_id == "call-1" && content == "hello"
    ));
    assert!(matches!(
        &projection.transcript[2],
        TranscriptItem::Assistant { content, .. } if content == "完成"
    ));
}

#[test]
fn step_events_fold_context_usage_and_cache_tokens() {
    let mut projection = SessionProjection::new();
    projection.rebuild_from_snapshot(session(), &[], Vec::new(), Vec::new(), 0);

    assert!(
        projection
            .apply(event(
                1,
                EventKind::StepStarted,
                json!({"model": "claude-sonnet"}),
            ))
            .usage
    );
    assert_eq!(
        projection.usage.last_model.as_deref(),
        Some("claude-sonnet")
    );

    let dirty = projection.apply(event(
        2,
        EventKind::StepEnded,
        json!({
            "input_tokens": 1500,
            "output_tokens": 250,
            "cache_read_tokens": 400,
            "cache_write_tokens": 50,
        }),
    ));
    assert!(dirty.usage);
    assert_eq!(projection.usage.last_context_tokens, 1500);
    assert_eq!(projection.usage.input_tokens_total, 1500);
    assert_eq!(projection.usage.output_tokens_total, 250);
    assert_eq!(projection.usage.cache_read_tokens_total, 400);
    assert_eq!(projection.usage.cache_write_tokens_total, 50);
}
