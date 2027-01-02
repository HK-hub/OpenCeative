//! 工具发现集成测试：延迟工具、激活范围、模式白名单与配置开关。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::config_system::{
    ConfigFilter, ConfigScopeType, ConfigWrite, EffectiveScope, KEY_SKILLS_SEARCH_DEFAULT_LIMIT,
    KEY_SKILLS_SEARCH_ENABLED, KEY_TOOLS_ALWAYS_LOAD_TOOLS, KEY_TOOLS_DEFERRED_TOOLS,
    KEY_TOOLS_TOOL_SEARCH_DEFAULT_LIMIT, KEY_TOOLS_TOOL_SEARCH_ENABLED,
};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, ChatRole, Harness, HarnessSettings, MockProvider,
    StateMachineAgentLoop, Tool, ToolContext, ToolError, ToolExposure, ToolFuture, ToolOutput,
    ToolSearchSettings,
};
use oc_protocol::{ApprovalDecision, CreateSessionParams, modes, tools};
use serde_json::{Value, json};

const ECHO_TOOL: &str = "mcp__demo__echo";
const CALC_TOOL: &str = "mcp__demo__calc";

struct DeferredTestTool {
    name: String,
    description: String,
}

impl Tool for DeferredTestTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {}})
    }

    fn risk(&self) -> oc_protocol::ApprovalRisk {
        oc_protocol::ApprovalRisk::Low
    }

    fn exposure(&self) -> ToolExposure {
        ToolExposure::Deferred
    }

    fn execute<'a>(
        &'a self,
        _context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::success(format!("{} ok", self.name))) })
    }
}

fn register_deferred(harness: &Harness, name: &str, description: &str) {
    harness.tools.register(Arc::new(DeferredTestTool {
        name: name.to_owned(),
        description: description.to_owned(),
    }));
}

fn tool_names(request: &oc_core::harness::ChatRequest) -> Vec<&str> {
    request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect()
}

fn system_text(request: &oc_core::harness::ChatRequest) -> String {
    request
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::System)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn tool_search_activates_deferred_tool_only_for_current_turn() {
    let root = temp_root("oc-tool-search-turn");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-search",
            tools::TOOL_SEARCH,
            r#"{"query":"select:mcp__demo__echo"}"#,
        ),
        tool_response("call-echo", ECHO_TOOL, "{}"),
        final_response("完成"),
        final_response("第二轮完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    register_deferred(&harness, ECHO_TOOL, "回显测试工具");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "使用回显工具".to_owned(), rx)
        .await
        .expect("turn 完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3);
    assert!(!tool_names(&requests[0]).contains(&ECHO_TOOL));
    assert!(tool_names(&requests[0]).contains(&tools::TOOL_SEARCH));
    assert!(
        system_text(&requests[0]).contains("延迟工具未列出"),
        "提示词应提示存在延迟工具"
    );
    assert!(tool_names(&requests[1]).contains(&ECHO_TOOL));
    assert!(tool_names(&requests[2]).contains(&ECHO_TOOL));

    let (_tx2, rx2) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "第二轮".to_owned(), rx2)
        .await
        .expect("第二轮完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 4);
    assert!(
        !tool_names(&requests[3]).contains(&ECHO_TOOL),
        "方案 B 激活状态不跨 turn 持久化"
    );
    assert!(system_text(&requests[3]).contains("延迟工具未列出"));
}

#[tokio::test]
async fn tool_search_supports_chinese_keywords_and_prefix_listing() {
    let root = temp_root("oc-tool-search-keyword");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-search",
            tools::TOOL_SEARCH,
            r#"{"query":"回显","limit":2}"#,
        ),
        final_response("完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    register_deferred(&harness, ECHO_TOOL, "回显测试工具");
    register_deferred(&harness, CALC_TOOL, "计算器工具");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "查找回显工具".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    let second = requests[1]
        .messages
        .iter()
        .find(|message| message.role == ChatRole::Tool)
        .and_then(|message| message.text())
        .unwrap_or_default();
    assert!(second.contains("回显测试工具"), "{second}");
    assert!(!second.contains("计算器工具"), "{second}");
    assert!(tool_names(&requests[1]).contains(&ECHO_TOOL));
}

#[tokio::test]
async fn tool_search_respects_mode_whitelist() {
    let root = temp_root("oc-tool-search-mode");
    let (repositories, code_session_id) = setup_session(&root).await;
    let code_session = repositories
        .sessions
        .get_session(&code_session_id)
        .await
        .expect("读取会话")
        .expect("会话存在");
    let work_session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: code_session.project_id,
            title: "work-mode".to_owned(),
            mode: Some(modes::WORK.to_owned()),
            agent_profile: None,
            cwd: Some(code_session.cwd),
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建 work 会话");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-search",
            tools::TOOL_SEARCH,
            r#"{"query":"select:mcp__demo__echo"}"#,
        ),
        final_response("完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    register_deferred(&harness, ECHO_TOOL, "回显测试工具");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&work_session.id, "查找工具".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert!(
        !tool_names(&requests[0]).contains(&ECHO_TOOL),
        "work 模式白名单不包含 MCP 工具"
    );
    assert!(tool_names(&requests[0]).contains(&tools::TOOL_SEARCH));
    assert!(!tool_names(&requests[1]).contains(&ECHO_TOOL));
    let result = requests[1]
        .messages
        .iter()
        .find(|message| message.role == ChatRole::Tool)
        .and_then(|message| message.text())
        .unwrap_or_default();
    assert!(result.contains("未找到"), "{result}");
}

#[tokio::test]
async fn tool_search_always_load_and_disabled_settings_are_respected() {
    let root = temp_root("oc-tool-search-config");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("完成"),
        final_response("完成2"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let settings = HarnessSettings {
        tool_search: ToolSearchSettings {
            always_load_tools: vec!["mcp__demo__*".to_owned()],
            ..ToolSearchSettings::default()
        },
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    register_deferred(&harness, ECHO_TOOL, "回显测试工具");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "直接使用".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert!(tool_names(&requests[0]).contains(&ECHO_TOOL));
    assert!(!system_text(&requests[0]).contains("延迟工具未列出"));

    let (repositories, session_id) = setup_session(&temp_root("oc-tool-search-disabled")).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let settings = HarnessSettings {
        tool_search: ToolSearchSettings {
            enabled: false,
            ..ToolSearchSettings::default()
        },
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    register_deferred(&harness, ECHO_TOOL, "回显测试工具");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "直接使用".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert!(tool_names(&requests[0]).contains(&ECHO_TOOL));
    assert!(!tool_names(&requests[0]).contains(&tools::TOOL_SEARCH));
}

#[tokio::test]
async fn direct_call_to_deferred_tool_auto_activates_it() {
    let root = temp_root("oc-tool-search-direct");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-echo", ECHO_TOOL, "{}"),
        final_response("完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    register_deferred(&harness, ECHO_TOOL, "回显测试工具");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "直接调用".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert!(!tool_names(&requests[0]).contains(&ECHO_TOOL));
    assert!(tool_names(&requests[1]).contains(&ECHO_TOOL));
}

#[tokio::test]
async fn discovery_config_seeds_resolve_and_support_mode_scope_override() {
    let repositories = common::in_memory_repositories().await;
    let service = common::config_support::service_for(&repositories);
    let tool_definitions = service
        .list_definitions(ConfigFilter {
            category: Some("tools".to_owned()),
            tag: None,
        })
        .await
        .expect("查询工具配置");
    for key in [
        KEY_TOOLS_TOOL_SEARCH_ENABLED,
        KEY_TOOLS_DEFERRED_TOOLS,
        KEY_TOOLS_ALWAYS_LOAD_TOOLS,
        KEY_TOOLS_TOOL_SEARCH_DEFAULT_LIMIT,
    ] {
        assert!(
            tool_definitions
                .iter()
                .any(|definition| definition.config_key == key),
            "缺少配置种子 {key}"
        );
    }
    let skill_definitions = service
        .list_definitions(ConfigFilter {
            category: Some("skills".to_owned()),
            tag: None,
        })
        .await
        .expect("查询技能配置");
    for key in [KEY_SKILLS_SEARCH_ENABLED, KEY_SKILLS_SEARCH_DEFAULT_LIMIT] {
        assert!(
            skill_definitions
                .iter()
                .any(|definition| definition.config_key == key),
            "缺少配置种子 {key}"
        );
    }
    let defaults = oc_core::RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect("默认配置可解析");
    assert_eq!(defaults.settings.tool_search, ToolSearchSettings::default());
    service
        .set(ConfigWrite {
            config_key: KEY_TOOLS_DEFERRED_TOOLS.to_owned(),
            scope_type: ConfigScopeType::Mode,
            scope_id: "code".to_owned(),
            value: json!(["mcp__*", "task_*"]),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入模式级延迟配置");
    let resolved = oc_core::RuntimeConfig::resolve(
        &service,
        &EffectiveScope {
            mode: Some("code".to_owned()),
            ..EffectiveScope::default()
        },
    )
    .await
    .expect("模式级配置可解析");
    assert_eq!(
        resolved.settings.tool_search.deferred_tools,
        vec!["mcp__*".to_owned(), "task_*".to_owned()]
    );
    let invalid = HarnessSettings {
        tool_search: ToolSearchSettings {
            deferred_tools: vec!["[".to_owned()],
            ..ToolSearchSettings::default()
        },
        ..HarnessSettings::default()
    };
    assert!(invalid.validate().is_err(), "非法 glob 必须被拒绝");
}
