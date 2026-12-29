//! 长期记忆集成测试：仓储去重、召回排序、工具写入与 Driver 上下文注入。

mod common;

use std::sync::Arc;

use common::config_support::service_for;
use common::harness_support::final_response;
use common::{in_memory_repositories, setup_session, temp_root};
use oc_core::Repositories;
use oc_core::config_system::{ConfigFilter, KEY_MEMORY_DECAY_HALF_LIFE_DAYS, KEY_MEMORY_ENABLED};
use oc_core::harness::memory::{
    DefaultMemoryRanker, ExponentialMemoryDecay, MemoryDraft, MemoryFilter, MemoryKind,
    MemoryQuery, MemoryRanker, MemoryScope, MemorySource, MemoryTrust, USER_SCOPE_ID,
    recall_scopes,
};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, HarnessSettings, HookRegistry,
    InMemoryToolRegistry, NativeExecutionEnvironment, RulePolicyEvaluator, StateMachineAgentLoop,
    ToolContext, ToolRegistry, default_code_rules,
};
use oc_protocol::{ApprovalDecision, TurnResultStatus, tools};

fn draft(content: &str, scope: MemoryScope, scope_id: &str) -> MemoryDraft {
    MemoryDraft {
        scope,
        scope_id: scope_id.to_owned(),
        kind: MemoryKind::Fact,
        content: content.to_owned(),
        importance: 3,
        pinned: false,
        source: MemorySource::Tool,
        trust: MemoryTrust::Verified,
        session_id: None,
    }
}

#[tokio::test]
async fn store_dedupes_by_scope_and_content_then_deletes() {
    let repositories = in_memory_repositories().await;
    let store = Arc::clone(&repositories.memories);
    let first = store
        .upsert(draft("项目使用 SeaORM", MemoryScope::Project, "/ws"))
        .await
        .expect("首次写入");
    let second = store
        .upsert(draft("  项目使用 SeaORM  ", MemoryScope::Project, "/ws"))
        .await
        .expect("重复写入应更新同一条");
    assert_eq!(first.id, second.id, "同作用域同内容必须去重");

    let other = store
        .upsert(draft("项目使用 SeaORM", MemoryScope::User, USER_SCOPE_ID))
        .await
        .expect("不同作用域应独立存储");
    assert_ne!(first.id, other.id);

    let listed = store
        .list(MemoryFilter {
            scopes: vec![(MemoryScope::Project, "/ws".to_owned())],
            kinds: Vec::new(),
            limit: None,
        })
        .await
        .expect("列举记忆");
    assert_eq!(listed.len(), 1);

    assert!(store.delete(&first.id).await.expect("删除记忆"));
    assert!(!store.delete(&first.id).await.expect("重复删除应为 false"));
    assert!(store.get(&first.id).await.expect("查询记忆").is_none());
}

#[tokio::test]
async fn retriever_returns_scoped_candidates_and_ranker_orders_them() {
    let repositories = in_memory_repositories().await;
    let store = Arc::clone(&repositories.memories);
    store
        .upsert(draft(
            "提交前必须跑 cargo clippy",
            MemoryScope::Project,
            "/ws",
        ))
        .await
        .expect("写入项目记忆");
    store
        .upsert(draft("用户偏好中文注释", MemoryScope::User, USER_SCOPE_ID))
        .await
        .expect("写入用户记忆");
    let mut pinned = draft("永远先读 AGENTS.md", MemoryScope::Project, "/ws");
    pinned.pinned = true;
    store.upsert(pinned).await.expect("写入 pinned 记忆");

    let query = MemoryQuery {
        scopes: recall_scopes("/ws", "session-1"),
        terms: vec!["clippy".to_owned()],
        limit: 5,
        include_pinned: true,
        now_ms: 1_700_000_000_000,
    };
    let candidates = repositories
        .memory_retriever
        .retrieve(query.clone())
        .await
        .expect("检索记忆");
    assert!(
        candidates
            .iter()
            .any(|entry| entry.content.contains("clippy"))
    );
    assert!(candidates.iter().any(|entry| entry.pinned));
    assert!(
        !candidates
            .iter()
            .any(|entry| entry.scope_id == "/other-workspace"),
        "不应返回其他工作区记忆"
    );

    let ranker = DefaultMemoryRanker::new(ExponentialMemoryDecay::new(30));
    let ranked = ranker.rank(candidates, &query.terms, query.now_ms);
    assert!(ranked[0].entry.pinned, "pinned 记忆必须最优先");
}

#[tokio::test]
async fn remember_and_forget_tools_write_through_the_store() {
    let root = temp_root("opencreative-memory-tools");
    let (repositories, _session_id) = setup_session(&root).await;
    let settings = Arc::new(HarnessSettings::default());
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let context = ToolContext::new(
        root.join("project"),
        settings,
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文");
    let registry =
        InMemoryToolRegistry::builtin_code_with_deps(oc_core::harness::BuiltinToolDeps {
            memory: Some(Arc::clone(&repositories.memories)),
            ..oc_core::harness::BuiltinToolDeps::default()
        });

    let remember = registry.get(tools::REMEMBER).expect("注册 remember");
    let output = remember
        .execute(
            &context,
            serde_json::json!({"content": "本仓库统一用中文提交信息", "scope": "project"}),
        )
        .await
        .expect("执行 remember");
    assert!(!output.is_error, "remember 不应失败：{}", output.content);

    let stored = repositories
        .memories
        .list(MemoryFilter::default())
        .await
        .expect("列举记忆");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].source, MemorySource::Tool);

    let forget = registry.get(tools::FORGET).expect("注册 forget");
    let deleted = forget
        .execute(&context, serde_json::json!({"id": stored[0].id.clone()}))
        .await
        .expect("执行 forget");
    assert!(!deleted.is_error);
    assert!(
        repositories
            .memories
            .get(&stored[0].id)
            .await
            .expect("查询记忆")
            .is_none()
    );
}

async fn run_single_turn(
    repositories: &Repositories,
    session_id: &str,
    settings: HarnessSettings,
    prompt: &str,
) -> Vec<oc_core::harness::ChatMessage> {
    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![final_response(
        "完成",
    )]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider_dyn,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(session_id, prompt.to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    let requests = provider.recorded_requests();
    requests
        .first()
        .map(|request| request.messages.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn driver_injects_recalled_memory_into_model_messages() {
    let root = temp_root("opencreative-memory-recall");
    let (repositories, session_id) = setup_session(&root).await;
    let project_id = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话应存在")
        .cwd;
    repositories
        .memories
        .upsert(draft(
            "数据库迁移统一使用 SeaORM 基线迁移",
            MemoryScope::Project,
            &project_id,
        ))
        .await
        .expect("写入项目记忆");

    let messages = run_single_turn(
        &repositories,
        &session_id,
        HarnessSettings::default(),
        "SeaORM 迁移放在哪里？",
    )
    .await;
    assert!(
        messages
            .iter()
            .any(|message| message.text().as_deref().is_some_and(|content| {
                content.contains("长期记忆") && content.contains("SeaORM")
            })),
        "命中的记忆必须注入模型上下文"
    );

    let mut disabled = HarnessSettings::default();
    disabled.memory.enabled = false;
    let messages = run_single_turn(
        &repositories,
        &session_id,
        disabled,
        "SeaORM 迁移放在哪里？",
    )
    .await;
    assert!(
        !messages.iter().any(|message| {
            message
                .text()
                .as_deref()
                .is_some_and(|content| content.contains("长期记忆"))
        }),
        "关闭记忆后不得注入记忆片段"
    );
}

#[tokio::test]
async fn memory_config_seeds_are_queryable() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);
    let definitions = service
        .list_definitions(ConfigFilter {
            category: Some("memory".to_owned()),
            tag: None,
        })
        .await
        .expect("查询记忆配置");
    assert_eq!(definitions.len(), 15, "应包含 15 条记忆配置种子");
    assert!(
        definitions
            .iter()
            .any(|definition| definition.config_key == KEY_MEMORY_ENABLED)
    );
    assert!(
        definitions
            .iter()
            .any(|definition| definition.config_key == KEY_MEMORY_DECAY_HALF_LIFE_DAYS)
    );
}

#[tokio::test]
async fn harness_assembly_registers_memory_tools() {
    let repositories = in_memory_repositories().await;
    let provider: Arc<dyn ChatProvider> = Arc::new(oc_core::harness::MockProvider::new(vec![]));
    let harness = oc_core::harness::Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let names = harness.tools.names();
    assert!(names.iter().any(|name| name == tools::REMEMBER));
    assert!(names.iter().any(|name| name == tools::FORGET));
}
