//! 工具调用期权限/禁用守卫集成测试：可恢复拒绝、配置禁用与事件状态。

mod common;

use std::sync::Arc;

use common::goal_support::{build_harness, has_tool, tool_text};
use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::harness::{
    GoalSettings, HarnessSettings, MockProvider, QuestionSettings, StateMachineAgentLoop,
};
use oc_protocol::{CreateSessionParams, EventKind, TurnResultStatus, tools};

async fn create_session(repositories: &Repositories, mode: Option<&str>) -> String {
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "permission".to_owned(),
            mode: mode.map(str::to_owned),
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话")
        .id
}

#[tokio::test]
async fn work_mode_rejects_disallowed_tool_as_recoverable_error() {
    let root = temp_root("oc-tool-perm-work");
    let (repositories, _session_id) = setup_session(&root).await;
    let session_id = create_session(&repositories, Some("work")).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-cmd", tools::RUN_COMMAND, r#"{"command":"echo hi"}"#),
        final_response("改用其他方式完成"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "运行命令".to_owned(), rx)
        .await
        .expect("turn 应正常完成而不是整轮失败");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "改用其他方式完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(has_tool(&requests[0], tools::READ_FILE));
    assert!(!has_tool(&requests[0], tools::RUN_COMMAND));
    assert!(tool_text(&requests[1]).contains("不在当前模式或 Agent 白名单内"));
    assert!(tool_text(&requests[1]).contains(tools::RUN_COMMAND));

    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件")
        .events;
    assert!(events.iter().any(|event| {
        event.kind == EventKind::ToolCallCompleted
            && event.payload["status"] == "tool_not_allowed"
            && event.payload["tool_name"] == tools::RUN_COMMAND
    }));
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::TurnCompleted)
            .count(),
        1
    );
}

#[tokio::test]
async fn disabled_question_and_goal_tools_are_unregistered_and_rejected() {
    let root = temp_root("oc-tool-perm-disabled");
    let (repositories, session_id) = setup_session(&root).await;
    let settings = HarnessSettings {
        question: QuestionSettings {
            enabled: false,
            ..Default::default()
        },
        goal: GoalSettings {
            enabled: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-question", tools::ASK_USER_QUESTION, "{}"),
        tool_response("call-goal", tools::CREATE_GOAL, r#"{"objective":"x"}"#),
        final_response("已跳过禁用工具"),
    ]));
    let harness = build_harness(&repositories, Arc::clone(&provider), settings);
    assert!(harness.tools.get(tools::ASK_USER_QUESTION).is_none());
    assert!(harness.tools.get(tools::CREATE_GOAL).is_none());
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "尝试禁用工具".to_owned(), rx)
        .await
        .expect("turn 应正常完成");
    assert_eq!(result.final_response, "已跳过禁用工具");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3);
    assert!(tool_text(&requests[2]).contains("已通过配置禁用"));
    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件")
        .events;
    let disabled = events
        .iter()
        .filter(|event| {
            event.kind == EventKind::ToolCallCompleted && event.payload["status"] == "tool_disabled"
        })
        .count();
    assert_eq!(disabled, 2);
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::TurnCompleted)
            .count(),
        1
    );
}
