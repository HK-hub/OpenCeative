//! 技能发现集成测试：查询/列出、禁用技能隔离、不返回正文与驱动装配。

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::discovery::Bm25TextRanker;
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, ChatRole, FileSkillCatalog, Harness, HarnessSettings,
    MockProvider, NativeExecutionEnvironment, SkillCatalog, SkillRoot, SkillScope, SkillSearchTool,
    SkillSettings, StateMachineAgentLoop, Tool, ToolContext,
};
use oc_protocol::{ApprovalDecision, tools};
use serde_json::json;

const SKILL_BODY: &str = "部署正文不得出现在搜索结果里";

fn write_skill(root: &Path, name: &str, description: &str, extra: &str, body: &str) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).expect("创建技能目录");
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n{extra}\n---\n\n{body}\n"),
    )
    .expect("写入 SKILL.md");
}

fn context(project_root: &Path, settings: HarnessSettings) -> ToolContext {
    let (_tx, rx) = tokio::sync::watch::channel(false);
    ToolContext::new(
        project_root,
        Arc::new(settings),
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文")
}

#[tokio::test]
async fn skill_search_lists_and_queries_visible_skills_without_body() {
    let project_root = temp_root("oc-skill-search");
    let user_skills = temp_root("oc-skill-search-user");
    write_skill(&user_skills, "deploy", "部署流程", "", SKILL_BODY);
    write_skill(&user_skills, "code-review", "代码审查流程", "", "审查正文");
    write_skill(
        &user_skills,
        "hidden",
        "隐藏流程",
        "disable-model-invocation: true",
        "隐藏正文",
    );
    let catalog: Arc<dyn SkillCatalog> = Arc::new(FileSkillCatalog::with_user_root(SkillRoot {
        scope: SkillScope::User,
        path: user_skills,
    }));
    let tool = SkillSearchTool::new(catalog, Arc::new(Bm25TextRanker));
    let context = context(&project_root, HarnessSettings::default());

    let listed = tool.execute(&context, json!({})).await.expect("列出技能");
    assert!(!listed.is_error, "{}", listed.content);
    assert!(
        listed.content.contains("deploy：部署流程"),
        "{}",
        listed.content
    );
    assert!(
        listed.content.contains("code-review：代码审查流程"),
        "{}",
        listed.content
    );
    assert!(!listed.content.contains("hidden"), "{}", listed.content);
    assert!(!listed.content.contains(SKILL_BODY), "不得返回技能正文");
    assert!(listed.content.contains("共 2 个"), "{}", listed.content);

    let chinese = tool
        .execute(&context, json!({"query": "部署"}))
        .await
        .expect("中文查询");
    assert!(
        chinese.content.contains("deploy：部署流程"),
        "{}",
        chinese.content
    );
    assert!(
        !chinese.content.contains("code-review"),
        "{}",
        chinese.content
    );
    assert!(!chinese.content.contains(SKILL_BODY));

    let english = tool
        .execute(&context, json!({"query": "review"}))
        .await
        .expect("英文查询");
    assert!(
        english.content.contains("code-review"),
        "{}",
        english.content
    );

    let hidden = tool
        .execute(&context, json!({"query": "隐藏"}))
        .await
        .expect("查询禁用技能");
    assert!(hidden.content.contains("未找到"), "{}", hidden.content);

    let limited = tool
        .execute(&context, json!({"limit": 1}))
        .await
        .expect("按 limit 列出");
    assert!(
        limited.content.contains("仅显示前 1 个"),
        "{}",
        limited.content
    );

    let invalid = tool
        .execute(&context, json!({"limit": 0}))
        .await
        .expect_err("limit=0 必须拒绝");
    assert!(matches!(
        invalid,
        oc_core::harness::ToolError::InvalidArguments(_)
    ));
}

#[tokio::test]
async fn skill_search_is_disabled_by_settings() {
    let project_root = temp_root("oc-skill-search-disabled");
    let user_skills = temp_root("oc-skill-search-disabled-user");
    write_skill(&user_skills, "deploy", "部署流程", "", SKILL_BODY);
    let catalog: Arc<dyn SkillCatalog> = Arc::new(FileSkillCatalog::with_user_root(SkillRoot {
        scope: SkillScope::User,
        path: user_skills,
    }));
    let tool = SkillSearchTool::new(catalog, Arc::new(Bm25TextRanker));
    let settings = HarnessSettings {
        skills: SkillSettings {
            search_enabled: false,
            ..SkillSettings::default()
        },
        ..HarnessSettings::default()
    };
    let context = context(&project_root, settings);
    let output = tool
        .execute(&context, json!({"query": "部署"}))
        .await
        .expect("关闭时返回工具级错误");
    assert!(output.is_error);
    assert!(output.content.contains("search_enabled"));
}

#[tokio::test]
async fn harness_registers_skill_search_and_returns_metadata_for_load_skill() {
    let root = temp_root("oc-skill-search-driver");
    let (repositories, session_id) = setup_session(&root).await;
    let cwd = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .cwd;
    let skills_dir = Path::new(&cwd).join(".opencreative").join("skills");
    write_skill(&skills_dir, "deploy", "部署流程", "", SKILL_BODY);
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-search", tools::SKILL_SEARCH, r#"{"query":"部署"}"#),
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
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "查找部署技能".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert!(
        requests[0]
            .tools
            .iter()
            .any(|tool| tool.name == tools::SKILL_SEARCH)
    );
    let result = requests[1]
        .messages
        .iter()
        .find(|message| message.role == ChatRole::Tool)
        .and_then(|message| message.text())
        .unwrap_or_default();
    assert!(result.contains("deploy：部署流程"), "{result}");
    assert!(!result.contains(SKILL_BODY));
}

#[tokio::test]
async fn harness_prompt_reports_omitted_skills_with_skill_search_hint() {
    let root = temp_root("oc-skill-search-omitted");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let settings = HarnessSettings {
        skills: SkillSettings {
            max_tokens: 1,
            ..SkillSettings::default()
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
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "列出技能".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    let system = requests[0]
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::System)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("个技能因索引预算未列出"), "{system}");
    assert!(system.contains(tools::SKILL_SEARCH), "{system}");
}
