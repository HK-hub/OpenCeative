//! 会话目标（Goal）预算、轮次上限与无进展自动暂停集成测试。

mod common;

use std::sync::Arc;

use common::goal_support::{build_harness, event_kinds, with_usage};
use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::{GoalSettings, HarnessSettings, MockProvider, StateMachineAgentLoop};
use oc_protocol::{EventKind, GoalStatus, tools};

#[tokio::test]
async fn goal_max_turns_and_token_budget_pause_automatically() {
    let root = temp_root("oc-goal-limits");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-create",
            tools::CREATE_GOAL,
            r#"{"objective":"限制轮次"}"#,
        ),
        final_response("开始"),
        tool_response(
            "call-todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"继续","status":"in_progress"}]}"#,
        ),
        final_response("继续"),
    ]));
    let settings = HarnessSettings {
        goal: GoalSettings {
            max_turns: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let harness = build_harness(&repositories, Arc::clone(&provider), settings);
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "启动受限目标".to_owned(), rx)
        .await
        .expect("turn 完成");
    assert_eq!(provider.recorded_requests().len(), 4);
    let goal = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(goal.status, GoalStatus::Paused);
    assert_eq!(goal.last_reason.as_deref(), Some("paused:max_turns"));
    assert_eq!(goal.turn_count, 2);
    let kinds = event_kinds(&repositories, &session_id).await;
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == EventKind::TurnStarted)
            .count(),
        2
    );

    let root = temp_root("oc-goal-budget");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        with_usage(
            tool_response(
                "call-create",
                tools::CREATE_GOAL,
                r#"{"objective":"预算目标","token_budget":100}"#,
            ),
            60,
            0,
        ),
        with_usage(final_response("开始"), 30, 0),
        with_usage(final_response("继续"), 20, 0),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "启动预算目标".to_owned(), rx)
        .await
        .expect("turn 完成");
    assert_eq!(provider.recorded_requests().len(), 3);
    let goal = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(goal.status, GoalStatus::BudgetLimited);
    assert_eq!(goal.last_reason.as_deref(), Some("budget_limited:token"));
    assert_eq!(goal.tokens_used, 110);
    assert_eq!(goal.turn_count, 2);
}

#[tokio::test]
async fn goal_no_progress_turns_pauses_text_only_turns() {
    let root = temp_root("oc-goal-stall");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-create",
            tools::CREATE_GOAL,
            r#"{"objective":"无进展检测"}"#,
        ),
        final_response("开始"),
        final_response("我还在思考"),
        final_response("仍在思考"),
    ]));
    let settings = HarnessSettings {
        goal: GoalSettings {
            no_progress_turns: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let harness = build_harness(&repositories, Arc::clone(&provider), settings);
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "启动目标".to_owned(), rx)
        .await
        .expect("turn 完成");
    assert_eq!(provider.recorded_requests().len(), 4);
    let kinds = event_kinds(&repositories, &session_id).await;
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == EventKind::TurnStarted)
            .count(),
        3
    );
    let goal = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(goal.status, GoalStatus::Paused);
    assert_eq!(goal.last_reason.as_deref(), Some("paused:no_progress"));
    assert_eq!(goal.turn_count, 3);
}
