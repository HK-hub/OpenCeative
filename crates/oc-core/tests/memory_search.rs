//! 长期记忆搜索工具集成测试：作用域、类型过滤与参数校验。

mod common;

use std::sync::Arc;

use common::{in_memory_repositories, temp_root};
use oc_core::harness::memory::{
    MemoryDraft, MemoryKind, MemoryScope, MemorySource, MemoryTrust, USER_SCOPE_ID,
};
use oc_core::harness::{
    BuiltinToolDeps, HarnessSettings, InMemoryToolRegistry, NativeExecutionEnvironment,
    ToolContext, ToolRegistry,
};
use oc_protocol::tools;
use serde_json::json;

fn draft(content: &str, scope: MemoryScope, scope_id: &str, kind: MemoryKind) -> MemoryDraft {
    MemoryDraft {
        scope,
        scope_id: scope_id.to_owned(),
        kind,
        content: content.to_owned(),
        importance: 4,
        pinned: false,
        source: MemorySource::Tool,
        trust: MemoryTrust::Verified,
        session_id: None,
    }
}

#[tokio::test]
async fn memory_search_tool_queries_scoped_memories_and_filters_kind() {
    let repositories = in_memory_repositories().await;
    let root = temp_root("oc-memory-search");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let context = ToolContext::new(
        &root,
        Arc::new(HarnessSettings::default()),
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文");
    let project_scope = context.cwd.display().to_string();
    repositories
        .memories
        .upsert(draft(
            "项目使用 SeaORM 持久化",
            MemoryScope::Project,
            &project_scope,
            MemoryKind::Fact,
        ))
        .await
        .expect("写入项目记忆");
    repositories
        .memories
        .upsert(draft(
            "用户偏好中文注释",
            MemoryScope::User,
            USER_SCOPE_ID,
            MemoryKind::Preference,
        ))
        .await
        .expect("写入用户记忆");
    repositories
        .memories
        .upsert(draft(
            "决定采用 Tauri 桌面端",
            MemoryScope::Project,
            &project_scope,
            MemoryKind::Decision,
        ))
        .await
        .expect("写入决策记忆");
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        memory: Some(Arc::clone(&repositories.memories)),
        memory_retriever: Some(Arc::clone(&repositories.memory_retriever)),
        ..BuiltinToolDeps::default()
    });
    let tool = registry.get(tools::MEMORY_SEARCH).expect("memory_search");

    let found = tool
        .execute(&context, json!({"query": "SeaORM"}))
        .await
        .expect("搜索成功");
    assert!(!found.is_error);
    assert!(found.content.contains("SeaORM"), "{}", found.content);
    assert!(found.content.contains("scope=project"), "{}", found.content);

    let user = tool
        .execute(&context, json!({"query": "中文注释", "scope": "user"}))
        .await
        .expect("按作用域搜索");
    assert!(user.content.contains("偏好中文注释"), "{}", user.content);
    assert!(user.content.contains("scope=user"), "{}", user.content);

    let decision = tool
        .execute(&context, json!({"query": "Tauri", "kind": "decision"}))
        .await
        .expect("按类型搜索");
    assert!(decision.content.contains("Tauri"), "{}", decision.content);
    let wrong_kind = tool
        .execute(&context, json!({"query": "Tauri", "kind": "preference"}))
        .await
        .expect("类型不匹配");
    assert!(
        wrong_kind.content.contains("未找到"),
        "{}",
        wrong_kind.content
    );

    let no_session = tool
        .execute(&context, json!({"query": "Tauri", "scope": "session"}))
        .await
        .expect_err("session 作用域需要会话上下文");
    assert!(matches!(
        no_session,
        oc_core::harness::ToolError::InvalidArguments(_)
    ));
    let zero_limit = tool
        .execute(&context, json!({"query": "Tauri", "limit": 0}))
        .await
        .expect_err("limit=0 必须拒绝");
    assert!(matches!(
        zero_limit,
        oc_core::harness::ToolError::InvalidArguments(_)
    ));

    let disabled_settings = HarnessSettings {
        memory: oc_core::harness::memory::MemorySettings {
            enabled: false,
            ..oc_core::harness::memory::MemorySettings::default()
        },
        ..HarnessSettings::default()
    };
    let disabled_context = ToolContext::new(
        &root,
        Arc::new(disabled_settings),
        context.cancel.clone(),
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造关闭记忆的工具上下文");
    let disabled = tool
        .execute(&disabled_context, json!({"query": "SeaORM"}))
        .await
        .expect("关闭记忆时返回工具错误结果");
    assert!(disabled.is_error, "memory.enabled=false 时不得检索");
    assert!(disabled.content.contains("memory.enabled=false"));
}
