//! 会话目标（Goal）配置种子、作用域覆盖、工具注册与白名单集成测试。

mod common;

use std::sync::Arc;

use common::config_support::{service_for, write};
use common::goal_support::{build_harness, call_rpc, claim, decode_goal, tool_text};
use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::config_system::{
    ConfigFilter, ConfigScopeType, KEY_GOAL_AUTO_CONTINUE, KEY_GOAL_BLOCKED_AFTER_TURNS,
    KEY_GOAL_ENABLED, KEY_GOAL_MAX_ACTIVE_TIME_MS, KEY_GOAL_MAX_OBJECTIVE_CHARS,
    KEY_GOAL_MAX_REQUESTS, KEY_GOAL_MAX_TURNS, KEY_GOAL_NO_PROGRESS_TURNS,
};
use oc_core::harness::{
    GoalSettings, Harness, HarnessSettings, MockProvider, PolicyAction, PolicyInput, PolicyScope,
    StateMachineAgentLoop,
};
use oc_protocol::{
    ApprovalRisk, CreateSessionParams, GoalGetParams, GoalSetParams, JsonRpcErrorCode, methods,
    tools,
};
use serde_json::json;

#[tokio::test]
async fn goal_config_seeds_and_scope_override_control_limits() {
    let root = temp_root("oc-goal-config");
    let (repositories, session_id) = setup_session(&root).await;
    let configs = service_for(&repositories);
    let definitions = configs
        .list_definitions(ConfigFilter {
            category: Some("goal".to_owned()),
            tag: None,
        })
        .await
        .expect("列出 goal 配置");
    let mut keys: Vec<String> = definitions
        .iter()
        .map(|definition| definition.config_key.clone())
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            KEY_GOAL_AUTO_CONTINUE.to_owned(),
            KEY_GOAL_BLOCKED_AFTER_TURNS.to_owned(),
            KEY_GOAL_ENABLED.to_owned(),
            KEY_GOAL_MAX_ACTIVE_TIME_MS.to_owned(),
            KEY_GOAL_MAX_OBJECTIVE_CHARS.to_owned(),
            KEY_GOAL_MAX_REQUESTS.to_owned(),
            KEY_GOAL_MAX_TURNS.to_owned(),
            KEY_GOAL_NO_PROGRESS_TURNS.to_owned(),
        ]
    );
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    configs
        .set(write(
            KEY_GOAL_MAX_TURNS,
            ConfigScopeType::Project,
            &project.id,
            json!(7),
        ))
        .await
        .expect("写入项目覆盖");

    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &session_id, "client-a").await;
    let goal = decode_goal(
        call_rpc(
            &service,
            &mut state,
            1,
            methods::GOAL_SET,
            serde_json::to_value(GoalSetParams {
                session_id: session_id.clone(),
                client_id: "client-a".to_owned(),
                lease_epoch: epoch,
                objective: "使用项目作用域轮次上限".to_owned(),
                max_turns: None,
                token_budget: None,
                request_budget: None,
                active_time_budget_ms: None,
            })
            .expect("参数"),
        )
        .await,
    )
    .goal
    .expect("目标");
    assert_eq!(goal.max_turns, 7);

    let disabled_session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id.clone(),
            title: "goal-disabled".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话")
        .id;
    configs
        .set(write(
            KEY_GOAL_ENABLED,
            ConfigScopeType::Session,
            &disabled_session,
            json!(false),
        ))
        .await
        .expect("写入会话覆盖");
    let disabled_epoch = claim(&repositories, &disabled_session, "client-b").await;
    let disabled = call_rpc(
        &service,
        &mut state,
        2,
        methods::GOAL_SET,
        serde_json::to_value(GoalSetParams {
            session_id: disabled_session.clone(),
            client_id: "client-b".to_owned(),
            lease_epoch: disabled_epoch,
            objective: "不应创建".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        disabled.error.expect("应拒绝").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    let read = decode_goal(
        call_rpc(
            &service,
            &mut state,
            3,
            methods::GOAL_GET,
            serde_json::to_value(GoalGetParams {
                session_id: disabled_session,
            })
            .expect("参数"),
        )
        .await,
    );
    assert!(read.goal.is_none());
}

#[tokio::test]
async fn goal_tools_registered_whitelisted_and_policy_allows() {
    let root = temp_root("oc-goal-tools");
    let (repositories, _session_id) = setup_session(&root).await;
    let harness = Harness::new(
        &repositories,
        Arc::new(MockProvider::new(Vec::new())),
        HarnessSettings::default(),
        Arc::new(oc_core::harness::AutoApprovalGateway::new(
            oc_protocol::ApprovalDecision::Allow,
        )),
    )
    .expect("Harness");
    for name in [tools::GET_GOAL, tools::CREATE_GOAL, tools::UPDATE_GOAL] {
        assert!(harness.tools.get(name).is_some(), "缺少目标工具：{name}");
    }
    let decision = harness.policy.evaluate(&PolicyInput::new(
        tools::CREATE_GOAL,
        ApprovalRisk::Low,
        json!({"objective": "x"}),
        &root,
        PolicyScope::default(),
    ));
    assert_eq!(decision.action, PolicyAction::Allow);

    let disabled = Harness::new(
        &repositories,
        Arc::new(MockProvider::new(Vec::new())),
        HarnessSettings {
            goal: GoalSettings {
                enabled: false,
                ..Default::default()
            },
            ..Default::default()
        },
        Arc::new(oc_core::harness::AutoApprovalGateway::new(
            oc_protocol::ApprovalDecision::Allow,
        )),
    )
    .expect("Harness");
    for name in [tools::GET_GOAL, tools::CREATE_GOAL, tools::UPDATE_GOAL] {
        assert!(disabled.tools.get(name).is_none(), "禁用时不应注册 {name}");
    }

    let modes = oc_core::harness::ModeRegistry::builtin();
    for mode in ["work", "design"] {
        let allowed = modes
            .get(mode)
            .expect("内置模式")
            .allowed_tools
            .as_ref()
            .expect("显式白名单");
        for name in [tools::GET_GOAL, tools::CREATE_GOAL, tools::UPDATE_GOAL] {
            assert!(allowed.contains(&name.to_owned()), "{mode} 应包含 {name}");
        }
    }
}

#[tokio::test]
async fn goal_tool_create_uses_scoped_goal_settings() {
    let root = temp_root("oc-goal-tool-scope");
    let (repositories, session_id) = setup_session(&root).await;
    let configs = service_for(&repositories);
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    configs
        .set(write(
            KEY_GOAL_MAX_TURNS,
            ConfigScopeType::Project,
            &project.id,
            json!(6),
        ))
        .await
        .expect("写入项目覆盖");
    configs
        .set(write(
            KEY_GOAL_AUTO_CONTINUE,
            ConfigScopeType::Project,
            &project.id,
            json!(false),
        ))
        .await
        .expect("写入自动续跑覆盖");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-create",
            tools::CREATE_GOAL,
            r#"{"objective":"作用域轮次上限"}"#,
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
        .run_turn(&session_id, "创建目标".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert!(tool_text(&requests[1]).contains("\"max_turns\":6"));
    let goal = harness
        .loop_runtime
        .goal_manager
        .get(&session_id)
        .await
        .expect("读取")
        .expect("目标");
    assert_eq!(goal.max_turns, 6);
}
