//! WP-2 集成测试：会话模式、Agent Profile、作用域配置与非法值拒绝。

mod common;

use std::fs;
use std::sync::Arc;

use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, temp_root};
use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, KEY_HARNESS_DEFAULT_MODEL,
};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, Harness, HarnessSettings, MockProvider,
    StateMachineAgentLoop,
};
use oc_core::{CoreService, SqliteDatabase};
use oc_protocol::{
    ApprovalDecision, CreateSessionParams, JsonRpcErrorCode, ProjectAddParams, RequestId,
    RpcRequest, methods, modes,
};
use serde_json::json;

#[tokio::test]
async fn mode_and_profile_drive_prompt_tools_and_scoped_model() {
    let root = temp_root("oc-runtime-mode");
    let project_dir = root.join("project");
    fs::create_dir_all(&project_dir).expect("创建项目目录");
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            project_dir.to_string_lossy().into_owned(),
            "mode-project".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id.clone(),
            title: "design-session".to_owned(),
            mode: Some(modes::DESIGN.to_owned()),
            agent_profile: Some("explore".to_owned()),
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    assert_eq!(session.mode, modes::DESIGN);
    assert_eq!(session.agent_profile.as_deref(), Some("explore"));

    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    config
        .set(ConfigWrite {
            config_key: KEY_HARNESS_DEFAULT_MODEL.to_owned(),
            scope_type: ConfigScopeType::Mode,
            scope_id: modes::DESIGN.to_owned(),
            value: json!("mode-scoped-model"),
            expected_version: None,
            actor: "test".to_owned(),
            reason: Some("验证模式级模型覆盖".to_owned()),
        })
        .await
        .expect("写入模式配置");

    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session.id, "请给出设计建议".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");

    let request = provider
        .recorded_requests()
        .into_iter()
        .next()
        .expect("模型请求");
    assert_eq!(request.model, "mode-scoped-model");
    let tools: Vec<&str> = request
        .tools
        .iter()
        .map(|definition| definition.name.as_str())
        .collect();
    assert!(tools.contains(&"read_file"));
    assert!(
        !tools.contains(&"write_file"),
        "explore 画像禁止写工具：{tools:?}"
    );
    assert!(!tools.contains(&"run_command"));
    let system_text = request
        .messages
        .iter()
        .filter(|message| message.role == oc_core::harness::ChatRole::System)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        system_text.contains("设计智能体"),
        "应按 design 模式装配身份：{system_text}"
    );
}

#[tokio::test]
async fn session_create_rejects_unknown_mode_and_profile() {
    let root = temp_root("oc-runtime-mode-invalid");
    let project_dir = root.join("project");
    fs::create_dir_all(&project_dir).expect("创建项目目录");
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let service = CoreService::new(
        database.repositories(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
    )
    .expect("创建 Core");
    let mut state = initialized_state(&service).await;
    let project: oc_protocol::Project = serde_json::from_value(
        service
            .handle(
                &mut state,
                RpcRequest::from_params(
                    RequestId::Integer(2),
                    methods::PROJECT_ADD,
                    &ProjectAddParams {
                        path: project_dir.to_string_lossy().into_owned(),
                        name: "invalid-mode".to_owned(),
                    },
                )
                .expect("项目请求"),
            )
            .await
            .result
            .expect("项目结果"),
    )
    .expect("解析项目");

    let bad_mode = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::SESSION_CREATE,
                &CreateSessionParams {
                    project_id: project.id.clone(),
                    title: "bad-mode".to_owned(),
                    mode: Some("bogus".to_owned()),
                    agent_profile: None,
                    cwd: None,
                    additional_dirs: Vec::new(),
                    worktree: None,
                },
            )
            .expect("模式请求"),
        )
        .await;
    assert_eq!(
        bad_mode.error.expect("应拒绝未知模式").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    let bad_profile = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(4),
                methods::SESSION_CREATE,
                &CreateSessionParams {
                    project_id: project.id,
                    title: "bad-profile".to_owned(),
                    mode: Some(modes::CODE.to_owned()),
                    agent_profile: Some("bogus".to_owned()),
                    cwd: None,
                    additional_dirs: Vec::new(),
                    worktree: None,
                },
            )
            .expect("画像请求"),
        )
        .await;
    assert_eq!(
        bad_profile.error.expect("应拒绝未知画像").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
}

#[tokio::test]
async fn mode_and_agent_list_rpc_returns_builtin_catalog() {
    let repositories = common::in_memory_repositories().await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN.to_owned(), "0.1.0".to_owned())
        .expect("创建 Core");
    let mut state = initialized_state(&service).await;
    let mode_response = service
        .handle(
            &mut state,
            RpcRequest::from_params(RequestId::Integer(2), methods::MODE_LIST, &json!({}))
                .expect("模式目录请求"),
        )
        .await;
    let modes: oc_protocol::ModeListResult =
        serde_json::from_value(mode_response.result.expect("模式结果")).expect("解析模式");
    let ids: Vec<&str> = modes.modes.iter().map(|mode| mode.id.as_str()).collect();
    assert_eq!(ids, vec!["code", "design", "team", "work"]);
    let agent_response = service
        .handle(
            &mut state,
            RpcRequest::from_params(RequestId::Integer(3), methods::AGENT_LIST, &json!({}))
                .expect("Agent 目录请求"),
        )
        .await;
    let agents: oc_protocol::AgentListResult =
        serde_json::from_value(agent_response.result.expect("Agent 结果")).expect("解析 Agent");
    assert!(agents.agents.iter().any(|agent| agent.id == "explore"));
}
