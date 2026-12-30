//! 空响应恢复集成测试：一次纠正重试成功、连续空响应稳定失败。

mod common;

use std::sync::Arc;

use common::goal_support::{build_harness, user_text};
use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::harness::{HarnessSettings, MockProvider, StateMachineAgentLoop};
use oc_protocol::{EventKind, TurnResultStatus};

#[tokio::test]
async fn empty_response_retries_once_with_correction_prompt() {
    let root = temp_root("oc-empty-retry");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("   "),
        final_response("恢复后的回答"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "回答我".to_owned(), rx)
        .await
        .expect("一次空响应后应重试成功");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "恢复后的回答");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(user_text(&requests[1]).contains("previous response was empty"));
    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件")
        .events;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::RecoveryAttempted)
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::TurnCompleted)
            .count(),
        1
    );
}

#[tokio::test]
async fn repeated_empty_response_fails_with_stable_code() {
    let root = temp_root("oc-empty-fail");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response(" "),
        final_response(""),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "回答我".to_owned(), rx)
        .await
        .expect_err("连续空响应应失败");
    assert_eq!(error.failure_code(), "empty_model_response");
    assert_eq!(provider.recorded_requests().len(), 2);

    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件")
        .events;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::RecoveryAttempted)
            .count(),
        1
    );
    assert!(events.iter().any(|event| {
        event.kind == EventKind::TurnFailed && event.payload["reason"] == "empty_model_response"
    }));
}
