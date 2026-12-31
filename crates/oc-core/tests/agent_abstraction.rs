//! Agent 体系集成测试：注册表、ReAct 组装、提示词覆盖与工具白名单生效。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::harness::{
    Agent, AgentBuildContext, AgentDefinition, AgentKind, AgentLoopFactory, AgentLoopFactoryDeps,
    AgentRegistry, AutoApprovalGateway, ChatProvider, HarnessSettings, HookRegistry,
    InMemoryToolRegistry, LoopRuntime, MockProvider, ReActAgentBuilder, RulePolicyEvaluator,
    default_code_rules,
};
use oc_protocol::ApprovalDecision;

async fn run_agent(
    prefix: &str,
    definition: AgentDefinition,
) -> (Vec<String>, Vec<Option<String>>) {
    let root = temp_root(prefix);
    let (repositories, session_id) = setup_session(&root).await;
    let mut registry = AgentRegistry::builtin();
    registry.register(definition);
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let runtime = Arc::new(LoopRuntime::for_repositories(&provider_dyn, &repositories));
    let settings = Arc::new(HarnessSettings::default());
    let approvals = Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let loop_factory = Arc::new(AgentLoopFactory::new(AgentLoopFactoryDeps {
        runtime,
        repositories: repositories.clone(),
        provider: provider_dyn,
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::clone(&approvals) as Arc<dyn oc_core::harness::ApprovalGateway>,
        settings: Arc::clone(&settings) as Arc<dyn oc_core::harness::SettingsProvider>,
        hooks: Arc::new(HookRegistry::empty()),
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
    }));
    let context = AgentBuildContext {
        loop_factory,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        approvals,
        settings,
    };
    let agent = registry
        .build_agent(AgentKind::ReAct, context)
        .expect("构建 ReAct Agent");
    let loop_impl = agent.build_loop();
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    loop_impl
        .run(
            oc_core::harness::LoopRequest {
                session_id: session_id.clone(),
                prompt: "你好".to_owned(),
                cwd_override: None,
                model_policy: None,
            },
            cancel_rx,
        )
        .await
        .expect("Agent 运行完成");
    let requests = provider.recorded_requests();
    let first = requests.first().expect("至少一次模型请求");
    let tool_names = first
        .tools
        .iter()
        .map(|definition| definition.name.clone())
        .collect();
    let system_messages = first
        .messages
        .iter()
        .filter(|message| matches!(message.role, oc_core::harness::ChatRole::System))
        .map(|message| message.text())
        .collect();
    (tool_names, system_messages)
}

#[tokio::test]
async fn react_agent_applies_allowed_tools_whitelist() {
    let mut definition = AgentDefinition::react_default();
    definition.allowed_tools = Some(vec!["read_file".to_owned()]);
    let (tools, _) = run_agent("oc-agent-whitelist", definition).await;
    assert_eq!(tools, vec!["read_file".to_owned()]);
}

#[tokio::test]
async fn react_agent_applies_system_prompt_override() {
    let mut definition = AgentDefinition::react_default();
    definition.system_prompt = Some("你是代码审查专员".to_owned());
    let (_, system_messages) = run_agent("oc-agent-prompt", definition).await;
    assert!(
        system_messages
            .iter()
            .any(|content| content.as_deref() == Some("你是代码审查专员")),
        "定义里的系统提示词必须生效：{system_messages:?}"
    );
}

#[tokio::test]
async fn default_react_agent_exposes_all_builtin_tools_and_settings_prompt() {
    let (tools, system_messages) =
        run_agent("oc-agent-default", AgentDefinition::react_default()).await;
    assert!(tools.len() >= 12, "默认不限制工具，实际 {} 个", tools.len());
    // 未覆盖时使用默认模板渲染结果：应包含默认时间模板的身份句与工作区变量。
    let rendered = system_messages
        .iter()
        .filter_map(|content| content.as_deref())
        .find(|content| content.contains("OpenCreative"))
        .expect("应存在模板渲染出的系统提示词");
    assert!(
        rendered.contains("编码智能体"),
        "默认应装配 code 模式身份：{rendered}"
    );
}

#[test]
fn harness_exposes_agent_registry() {
    let repositories = futures_executor_block_on(async {
        oc_core::SqliteDatabase::open_in_memory()
            .await
            .expect("打开内存库")
            .repositories()
    });
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![]));
    let harness = oc_core::harness::Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let definitions = harness.agents.definitions();
    assert_eq!(definitions.len(), 1);
    assert_eq!(definitions[0].kind, AgentKind::ReAct);
}

#[test]
fn react_agent_builder_composes_definition_without_registry() {
    let repositories = futures_executor_block_on(async {
        oc_core::SqliteDatabase::open_in_memory()
            .await
            .expect("打开内存库")
            .repositories()
    });
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let runtime = Arc::new(LoopRuntime::for_repositories(&provider, &repositories));
    let settings = Arc::new(HarnessSettings::default());
    let approvals = Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let loop_factory = Arc::new(AgentLoopFactory::new(AgentLoopFactoryDeps {
        runtime,
        repositories: repositories.clone(),
        provider,
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::clone(&approvals) as Arc<dyn oc_core::harness::ApprovalGateway>,
        settings: Arc::clone(&settings) as Arc<dyn oc_core::harness::SettingsProvider>,
        hooks: Arc::new(HookRegistry::empty()),
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
    }));
    let context = AgentBuildContext {
        loop_factory,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        approvals,
        settings,
    };
    let builder = ReActAgentBuilder::new(context)
        .name("审查专员")
        .system_prompt("只做代码审查")
        .allowed_tools(vec!["read_file".to_owned()]);
    assert_eq!(builder.kind(), AgentKind::ReAct);
    let agent = builder.build();
    let definition = agent.definition();
    assert_eq!(definition.name, "审查专员");
    assert_eq!(definition.system_prompt.as_deref(), Some("只做代码审查"));
    assert_eq!(
        definition.allowed_tools.as_deref(),
        Some(["read_file".to_owned()].as_slice())
    );
    assert_eq!(agent.kind(), AgentKind::ReAct);
}

fn futures_executor_block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("构建测试运行时")
        .block_on(future)
}
