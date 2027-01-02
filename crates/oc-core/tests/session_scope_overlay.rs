//! 会话作用域设置 overlay 测试：按叶子字段深度覆盖并保留基线自定义子字段。

mod common;

use std::sync::Arc;

use common::config_support::{service_for, write};
use common::goal_support::{build_harness, tool_text};
use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::config_system::{
    ConfigScopeType, KEY_GOAL_MAX_TURNS, KEY_PERMISSION_MODE, KEY_PROMPT_IDENTITY_CODE,
    KEY_SUBAGENT_ENABLED, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS,
};
use oc_core::harness::{
    AgentRegistry, ConfigScopeResolver, GoalSettings, HarnessSettings, MockProvider, ModeRegistry,
    SessionSettingsResolver, StateMachineAgentLoop, SubagentSettings,
};
use oc_protocol::{CreateSessionParams, EventKind, TurnResultStatus, tools};
use serde_json::json;

async fn overlay_session(repositories: &oc_core::Repositories) -> oc_protocol::Session {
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
            title: "overlay".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话")
}

fn resolver(repositories: &oc_core::Repositories) -> ConfigScopeResolver {
    let configs = service_for(repositories);
    ConfigScopeResolver::new(
        Arc::new(configs),
        Arc::new(ModeRegistry::builtin()),
        Arc::new(AgentRegistry::builtin()),
    )
}

#[tokio::test]
async fn overlay_preserves_base_subfields_when_sibling_is_overridden() {
    let root = temp_root("oc-overlay-fields");
    let (repositories, _session_id) = setup_session(&root).await;
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    let configs = service_for(&repositories);
    configs
        .set(write(
            KEY_GOAL_MAX_TURNS,
            ConfigScopeType::Project,
            &project.id,
            json!(6),
        ))
        .await
        .expect("写入 goal 覆盖");
    configs
        .set(write(
            KEY_SUBAGENT_ENABLED,
            ConfigScopeType::Project,
            &project.id,
            json!(false),
        ))
        .await
        .expect("写入 subagent 覆盖");
    let session = overlay_session(&repositories).await;
    let base = HarnessSettings {
        goal: GoalSettings {
            auto_continue: false,
            ..Default::default()
        },
        subagent: SubagentSettings {
            max_depth: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let resolved = resolver(&repositories)
        .resolve(&session, Arc::new(base))
        .await
        .expect("解析会话作用域");
    assert_eq!(resolved.settings.goal.max_turns, 6);
    assert!(!resolved.settings.goal.auto_continue, "基线子字段应保留");
    assert!(!resolved.settings.subagent.enabled);
    assert_eq!(resolved.settings.subagent.max_depth, 1, "基线子字段应保留");
}

#[tokio::test]
async fn overlay_merges_nested_maps_per_key() {
    let root = temp_root("oc-overlay-map");
    let (repositories, _session_id) = setup_session(&root).await;
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    let configs = service_for(&repositories);
    configs
        .set(write(
            KEY_PROMPT_IDENTITY_CODE,
            ConfigScopeType::Project,
            &project.id,
            json!("DB code identity"),
        ))
        .await
        .expect("写入提示词覆盖");
    let session = overlay_session(&repositories).await;
    let mut base = HarnessSettings::default();
    base.prompts
        .identities
        .insert("work".to_owned(), "BASE work identity".to_owned());
    let resolved = resolver(&repositories)
        .resolve(&session, Arc::new(base))
        .await
        .expect("解析会话作用域");
    assert_eq!(
        resolved
            .settings
            .prompts
            .identities
            .get("code")
            .map(String::as_str),
        Some("DB code identity")
    );
    assert_eq!(
        resolved
            .settings
            .prompts
            .identities
            .get("work")
            .map(String::as_str),
        Some("BASE work identity")
    );
}

#[tokio::test]
async fn session_scoped_permission_mode_denies_writes() {
    let root = temp_root("oc-overlay-permission");
    let (repositories, _session_id) = setup_session(&root).await;
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    let configs = service_for(&repositories);
    configs
        .set(write(
            KEY_PERMISSION_MODE,
            ConfigScopeType::Project,
            &project.id,
            json!("plan"),
        ))
        .await
        .expect("写入权限模式覆盖");
    let session = overlay_session(&repositories).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-write",
            tools::WRITE_FILE,
            r#"{"path":"blocked.txt","content":"x"}"#,
        ),
        final_response("已停止写入"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session.id, "写文件".to_owned(), rx)
        .await
        .expect("turn 应正常完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    let requests = provider.recorded_requests();
    assert!(tool_text(&requests[1]).contains("策略禁止该工具调用"));
    let target = std::path::Path::new(&project.path).join("blocked.txt");
    assert!(!target.exists(), "被策略拒绝的写入不应产生文件");
    let events = repositories
        .events
        .list_events(&session.id, 0, 200)
        .await
        .expect("事件")
        .events;
    assert!(events.iter().any(|event| {
        event.kind == EventKind::ToolCallCompleted
            && event.payload["status"] == "denied"
            && event.payload["tool_name"] == tools::WRITE_FILE
    }));
}

#[tokio::test]
async fn session_scoped_output_limit_truncates_tool_result() {
    let root = temp_root("oc-overlay-output-limit");
    let (repositories, _session_id) = setup_session(&root).await;
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    std::fs::write(
        std::path::Path::new(&project.path).join("long.txt"),
        "A".repeat(200),
    )
    .expect("写入长文件");
    let session = overlay_session(&repositories).await;
    let configs = service_for(&repositories);
    configs
        .set(write(
            KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS,
            ConfigScopeType::Session,
            &session.id,
            json!(16),
        ))
        .await
        .expect("写入输出上限覆盖");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-read", tools::READ_FILE, r#"{"path":"long.txt"}"#),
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
        .run_turn(&session.id, "读取长文件".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    let result_text = tool_text(&requests[1]);
    assert!(result_text.contains("输出已截断"), "{result_text}");
    assert!(!result_text.contains(&"A".repeat(50)));
}
