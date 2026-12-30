//! 问题事件载荷构造：统一 `question_requested` 与 `question_resolved` 字段。

use oc_protocol::AskQuestionAnswer;
use serde_json::{Value, json};

use crate::constants::event_payload;

use super::super::types::QuestionRequest;

pub(super) fn requested_payload(
    question_id: &str,
    request: &QuestionRequest,
    now_ms: u64,
    expires_at_ms: Option<u64>,
) -> Value {
    let mut payload = json!({
        event_payload::RUN_ID: request.run_id,
        event_payload::TURN_ID: request.turn_id,
        event_payload::TOOL_CALL_ID: request.tool_call_id,
        event_payload::QUESTION_ID: question_id,
        event_payload::QUESTIONS: request.questions,
        event_payload::CREATED_AT_MS: now_ms,
    });
    if let Some(expires_at_ms) = expires_at_ms {
        payload[event_payload::EXPIRES_AT_MS] = json!(expires_at_ms);
    }
    payload
}

pub(super) fn resolved_payload(
    run_id: &str,
    turn_id: &str,
    tool_call_id: &str,
    question_id: &str,
    status: &str,
    answers: Option<&[AskQuestionAnswer]>,
    supplement: Option<&str>,
) -> Value {
    let mut payload = json!({
        event_payload::RUN_ID: run_id,
        event_payload::TURN_ID: turn_id,
        event_payload::TOOL_CALL_ID: tool_call_id,
        event_payload::QUESTION_ID: question_id,
        event_payload::STATUS: status,
    });
    if let Some(answers) = answers {
        payload[event_payload::ANSWERS] = json!(answers);
    }
    if let Some(supplement) = supplement {
        payload[event_payload::SUPPLEMENT] = json!(supplement);
    }
    payload
}
