//! Skill 技能体系集成测试：目录约定、渐进式披露（索引常驻 / 正文按需）与配置种子。

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::config_system::{
    ConfigFilter, KEY_SKILLS_SEARCH_DEFAULT_LIMIT, KEY_SKILLS_SEARCH_ENABLED,
};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, BuiltinToolDeps, ChatProvider, FileSkillCatalog,
    HarnessSettings, HookRegistry, InMemoryToolRegistry, MockProvider, NativeExecutionEnvironment,
    RulePolicyEvaluator, StateMachineAgentLoop, ToolContext, ToolRegistry, default_code_rules,
};
use oc_protocol::{ApprovalDecision, TurnResultStatus, tools};

const SKILL_BODY: &str = "部署前先运行 cargo xtask check";

fn write_skill(project_dir: &Path) {
    let dir = project_dir
        .join(".opencreative")
        .join("skills")
        .join("deploy");
    fs::create_dir_all(&dir).expect("创建技能目录");
    fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: deploy\ndescription: 部署流程\nallowed-tools: read_file grep\nmetadata:\n  author: test\n---\n\n{SKILL_BODY}\n"
        ),
    )
    .expect("写入 SKILL.md");
}

fn write_skill_with(project_dir: &Path, name: &str, extra_frontmatter: &str) {
    let dir = project_dir.join(".opencreative").join("skills").join(name);
    fs::create_dir_all(&dir).expect("创建技能目录");
    fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: {name}\ndescription: {name} 流程\n{extra_frontmatter}\n---\n\n技能正文。\n"
        ),
    )
    .expect("写入 SKILL.md");
}

async fn run_turn(
    repositories: &oc_core::Repositories,
    session_id: &str,
    prompt: &str,
) -> Vec<oc_core::harness::ChatMessage> {
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider_dyn,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(session_id, prompt.to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    provider
        .recorded_requests()
        .first()
        .map(|request| request.messages.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn driver_injects_skill_index_but_not_body() {
    let root = temp_root("oc-skills-index");
    let (repositories, session_id) = setup_session(&root).await;
    let cwd = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .cwd;
    write_skill(Path::new(&cwd));

    let messages = run_turn(&repositories, &session_id, "随机构建任务").await;
    let joined: String = messages
        .iter()
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("deploy：部署流程"), "索引应常驻：{joined}");
    assert!(
        !joined.contains(SKILL_BODY),
        "第一层不得注入正文（渐进式披露）"
    );
}

#[tokio::test]
async fn skill_model_override_applies_and_disabled_skill_is_hidden() {
    let root = temp_root("oc-skills-ext");
    let (repositories, session_id) = setup_session(&root).await;
    let cwd = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .cwd;
    write_skill_with(Path::new(&cwd), "deploy", "model: skill-model-x");
    write_skill_with(Path::new(&cwd), "hidden", "disable-model-invocation: true");
    let catalog: Arc<dyn oc_core::harness::SkillCatalog> = Arc::new(FileSkillCatalog::default());
    let provider = Arc::new(MockProvider::new(vec![
        oc_core::harness::ChatResponse {
            content: None,
            reasoning: Vec::new(),
            tool_calls: vec![oc_core::harness::ProviderToolCall {
                id: "call-skill".to_owned(),
                name: tools::LOAD_SKILL.to_owned(),
                arguments: r#"{"name":"deploy"}"#.to_owned(),
            }],
            usage: Default::default(),
            structured_output: None,
            finish_reason: None,
        },
        final_response("完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider_dyn,
        tools: Arc::new(InMemoryToolRegistry::builtin_code_with_deps(
            BuiltinToolDeps {
                skills: Some(catalog),
                ..BuiltinToolDeps::default()
            },
        )),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "执行部署".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    let system: String = requests[0]
        .messages
        .iter()
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("deploy：deploy 流程"), "{system}");
    assert!(
        !system.contains("hidden：hidden 流程"),
        "disable-model-invocation 技能不应出现在模型可见索引：{system}"
    );
    assert_eq!(requests[1].model, "skill-model-x", "技能模型覆盖应生效");
}

#[tokio::test]
async fn load_skill_tool_returns_body_and_directory_hint() {
    let root = temp_root("oc-skills-tool");
    let (repositories, session_id) = setup_session(&root).await;
    let cwd = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .cwd;
    write_skill(Path::new(&cwd));

    let catalog: Arc<dyn oc_core::harness::SkillCatalog> = Arc::new(FileSkillCatalog::default());
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        skills: Some(catalog),
        ..BuiltinToolDeps::default()
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let context = ToolContext::new(
        &cwd,
        Arc::new(HarnessSettings::default()),
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文");
    let tool = registry.get(tools::LOAD_SKILL).expect("load_skill 已注册");
    let output = tool
        .execute(
            &context,
            serde_json::json!({"name": "deploy", "args": "staging 环境"}),
        )
        .await
        .expect("执行 load_skill");
    assert!(!output.is_error, "加载失败：{}", output.content);
    assert!(output.content.contains(SKILL_BODY), "应返回正文");
    assert!(output.content.contains("技能目录"), "应提示技能目录");
    assert!(
        output.content.contains("read_file grep"),
        "应透传 allowed-tools：{}",
        output.content
    );
    assert!(
        output.content.contains("author: test"),
        "应透传 metadata：{}",
        output.content
    );
    assert!(
        output.content.contains("staging 环境"),
        "应透传 args：{}",
        output.content
    );

    let missing = tool
        .execute(&context, serde_json::json!({"name": "missing"}))
        .await
        .expect("执行 load_skill");
    assert!(missing.is_error, "不存在的技能应返回工具错误");

    write_skill_with(
        Path::new(&cwd),
        "user-only",
        "disable-model-invocation: true",
    );
    let disabled = tool
        .execute(&context, serde_json::json!({"name": "user-only"}))
        .await
        .expect("执行 load_skill");
    assert!(
        disabled.is_error,
        "禁止模型调用的技能不得被 load_skill 加载"
    );
}

#[tokio::test]
async fn skill_config_seeds_are_queryable() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories();
    let definitions = common::config_support::service_for(&repositories)
        .list_definitions(ConfigFilter {
            category: Some("skills".to_owned()),
            tag: None,
        })
        .await
        .expect("查询技能配置");
    assert_eq!(definitions.len(), 4, "应有 4 条技能配置种子");
    let keys: Vec<&str> = definitions
        .iter()
        .map(|definition| definition.config_key.as_str())
        .collect();
    assert!(keys.contains(&KEY_SKILLS_SEARCH_ENABLED));
    assert!(keys.contains(&KEY_SKILLS_SEARCH_DEFAULT_LIMIT));
}
