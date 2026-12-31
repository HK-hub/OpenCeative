//! 会话目标（Goal）自动续跑、失败/取消暂停、上下文注入与子代理隔离集成测试。

mod common;

use std::sync::Arc;

use common::goal_support::{
    build_harness, event_kinds, has_tool, system_text, tool_text, user_text,
};
use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::domain::repositories::{InboxDelivery, InboxEnqueue, InboxPriority};
use oc_core::harness::{
    GoalSetRequest, GoalSettings, HarnessSettings, MockProvider, ProviderError,
    StateMachineAgentLoop,
};
use oc_protocol::{EventKind, GoalStatus, TurnResultStatus, tools};

#[tokio::test]
async fn goal_auto_continues_turns_and_stops_on_complete() {
    let root = temp_root("oc-goal-continue");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-create",
            tools::CREATE_GOAL,
            r#"{"objective":"完成重构并验证"}"#,
        ),
        final_response("开始执行"),
        tool_response(
            "call-todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"推进目标","status":"in_progress"}]}"#,
        ),
        final_response("继续推进"),
        tool_response(
            "call-complete",
            tools::UPDATE_GOAL,
            r#"{"status":"complete","reason":"验证通过"}"#,
        ),
        final_response("目标完成"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "帮我完成重构".to_owned(), rx)
        .await
        .expect("turn 完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "目标完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 6, "三轮回合的模型调用数");
    for name in [tools::GET_GOAL, tools::CREATE_GOAL, tools::UPDATE_GOAL] {
        assert!(has_tool(&requests[0], name), "顶层会话应可见 {name}");
    }
    assert!(tool_text(&requests[1]).contains("\"status\":\"active\""));
    assert!(user_text(&requests[2]).contains("<goal_continuation>"));
    assert!(user_text(&requests[2]).contains("<objective>完成重构并验证</objective>"));
    assert!(system_text(&requests[2]).contains("<session_goal>"));
    assert!(system_text(&requests[4]).contains("turns: 2/50"));

    let goal = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取目标")
        .expect("目标存在");
    assert_eq!(goal.status, GoalStatus::Complete);
    assert_eq!(goal.last_reason.as_deref(), Some("验证通过"));
    assert_eq!(goal.turn_count, 2, "完成轮不计数");

    let kinds = event_kinds(&repositories, &session_id).await;
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == EventKind::TurnStarted)
            .count(),
        3
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == EventKind::TurnCompleted)
            .count(),
        3
    );
    assert!(
        kinds
            .iter()
            .filter(|kind| **kind == EventKind::GoalUpdated)
            .count()
            >= 4
    );
}

#[tokio::test]
async fn goal_failure_and_cancel_pause_active_goal() {
    let root = temp_root("oc-goal-failure");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    provider.push_error(ProviderError::InvalidRequest("请求无效".to_owned()));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    harness
        .loop_runtime
        .goal_manager
        .set_user_goal(GoalSetRequest {
            session_id: session_id.clone(),
            objective: "失败测试".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
            settings: GoalSettings::default(),
        })
        .await
        .expect("创建目标");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    assert!(
        driver
            .run_turn(&session_id, "开始".to_owned(), rx)
            .await
            .is_err()
    );
    let failed = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(failed.status, GoalStatus::Paused);
    assert_eq!(failed.last_reason.as_deref(), Some("turn_failed"));

    let root = temp_root("oc-goal-cancel");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    harness
        .loop_runtime
        .goal_manager
        .set_user_goal(GoalSetRequest {
            session_id: session_id.clone(),
            objective: "取消测试".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
            settings: GoalSettings::default(),
        })
        .await
        .expect("创建目标");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(true);
    let result = driver
        .run_turn(&session_id, "开始".to_owned(), rx)
        .await
        .expect("取消 turn 返回结果");
    assert_eq!(result.status, TurnResultStatus::Cancelled);
    let cancelled = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(cancelled.status, GoalStatus::Paused);
    assert_eq!(cancelled.last_reason.as_deref(), Some("cancelled"));
    assert!(
        provider.recorded_requests().is_empty(),
        "取消后不应调用模型"
    );
}

#[tokio::test]
async fn subagent_session_hides_and_rejects_goal_tools() {
    let root = temp_root("oc-goal-subagent");
    let (repositories, parent_id) = setup_session(&root).await;
    let child = repositories
        .sessions
        .create_subagent_session(&parent_id, "子代理".to_owned())
        .await
        .expect("创建子代理会话");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-create",
            tools::CREATE_GOAL,
            r#"{"objective":"越权创建"}"#,
        ),
        final_response("完成"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&child.id, "尝试创建目标".to_owned(), rx)
        .await
        .expect("子代理 turn 完成");
    let requests = provider.recorded_requests();
    for name in [tools::GET_GOAL, tools::CREATE_GOAL, tools::UPDATE_GOAL] {
        assert!(!has_tool(&requests[0], name), "子代理不应看到 {name}");
    }
    assert!(tool_text(&requests[1]).contains("子代理会话不支持目标管理"));
    assert!(
        harness
            .loop_runtime
            .goal_manager
            .get(&child.id)
            .await
            .expect("读取")
            .is_none()
    );

    let parent_provider = Arc::new(MockProvider::new(vec![final_response("父会话完成")]));
    let parent_harness = build_harness(
        &repositories,
        Arc::clone(&parent_provider),
        HarnessSettings::default(),
    );
    let parent_driver = StateMachineAgentLoop::from_harness(&parent_harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    parent_driver
        .run_turn(&parent_id, "父会话".to_owned(), rx)
        .await
        .expect("父会话 turn 完成");
    let requests = parent_provider.recorded_requests();
    assert!(has_tool(&requests[0], tools::CREATE_GOAL));
}

#[tokio::test]
async fn paused_goal_context_is_injected_without_continuation() {
    let root = temp_root("oc-goal-paused-context");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("收到")]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    harness
        .loop_runtime
        .goal_manager
        .set_user_goal(GoalSetRequest {
            session_id: session_id.clone(),
            objective: "暂停目标".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
            settings: GoalSettings::default(),
        })
        .await
        .expect("创建目标");
    harness
        .loop_runtime
        .goal_manager
        .pause(&session_id, "user_paused")
        .await
        .expect("暂停");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "普通对话".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 1, "暂停目标不触发续跑");
    assert!(system_text(&requests[0]).contains("<session_goal>"));
    assert!(system_text(&requests[0]).contains("status: paused"));
}

#[tokio::test]
async fn blocked_update_requires_rounds_and_get_goal_reads_state() {
    let root = temp_root("oc-goal-tools-flow");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-create",
            tools::CREATE_GOAL,
            r#"{"objective":"需要三轮"}"#,
        ),
        tool_response(
            "call-blocked",
            tools::UPDATE_GOAL,
            r#"{"status":"blocked","reason":"等待依赖"}"#,
        ),
        final_response("已报告"),
        tool_response("call-get", tools::GET_GOAL, "{}"),
        final_response("读取完成"),
    ]));
    let settings = HarnessSettings {
        goal: GoalSettings {
            auto_continue: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let harness = build_harness(&repositories, Arc::clone(&provider), settings);
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "开始长任务".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3);
    assert!(tool_text(&requests[2]).contains("至少需要 3 轮"));
    let goal = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(goal.status, GoalStatus::Active);
    assert_eq!(goal.turn_count, 1);

    let (_tx2, rx2) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "读取目标".to_owned(), rx2)
        .await
        .expect("第二轮完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 5);
    assert!(tool_text(&requests[4]).contains("\"objective\":\"需要三轮\""));
    assert!(tool_text(&requests[4]).contains("\"status\":\"active\""));
}

#[tokio::test]
async fn goal_continuation_yields_to_pending_inbox_messages() {
    let root = temp_root("oc-goal-inbox-yield");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("第一轮完成")]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    harness
        .loop_runtime
        .goal_manager
        .set_user_goal(GoalSetRequest {
            session_id: session_id.clone(),
            objective: "继续优化".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
            settings: GoalSettings::default(),
        })
        .await
        .expect("创建目标");
    repositories
        .inbox
        .enqueue(InboxEnqueue {
            session_id: session_id.clone(),
            content: "用户排队消息".to_owned(),
            attachments: Vec::new(),
            delivery: InboxDelivery::Queue,
            priority: InboxPriority::Normal,
            client_request_id: None,
            place_front: false,
            max_pending: None,
            now_ms: 1,
        })
        .await
        .expect("入队");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "开始目标".to_owned(), rx)
        .await
        .expect("turn 完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(
        provider.recorded_requests().len(),
        1,
        "存在待处理用户消息时不得自动续跑目标"
    );
    let goal = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(goal.status, GoalStatus::Active);
    assert_eq!(goal.turn_count, 1);
    assert_eq!(
        repositories
            .inbox
            .count_pending(&session_id)
            .await
            .expect("统计待处理消息"),
        1,
        "用户排队消息必须保持待投递"
    );
}
