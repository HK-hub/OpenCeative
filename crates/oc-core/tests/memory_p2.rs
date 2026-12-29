//! 记忆 P2：语义混合检索与 turn 后自动提炼脱敏。

mod common;

use std::sync::Arc;

use common::in_memory_repositories;
use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator,
    KEY_MEMORY_SEMANTIC_ENABLED,
};
use oc_core::harness::memory::{
    EmbeddingProvider, HybridMemoryRetriever, MemoryDraft, MemoryError, MemoryExtractionInput,
    MemoryExtractor, MemoryFuture, MemoryKind, MemoryQuery, MemoryRetriever, MemoryScope,
    MemorySource, MemoryTrust, ProviderMemoryExtractor, query_terms, recall_scopes,
};
use oc_core::harness::{ChatResponse, MockProvider};
use oc_protocol::{MessageNode, MessageRole};
use serde_json::json;

struct KeywordEmbeddings;

impl EmbeddingProvider for KeywordEmbeddings {
    fn embed(&self, texts: Vec<String>) -> MemoryFuture<'_, Result<Vec<Vec<f32>>, MemoryError>> {
        let vectors = texts
            .into_iter()
            .map(|text| {
                if text.contains("storage") || text.contains("数据库") {
                    vec![1.0, 0.0]
                } else {
                    vec![0.0, 1.0]
                }
            })
            .collect();
        Box::pin(async move { Ok(vectors) })
    }
}

fn draft(content: &str) -> MemoryDraft {
    MemoryDraft {
        scope: MemoryScope::User,
        scope_id: "user".to_owned(),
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
async fn hybrid_retriever_adds_semantic_score_when_lexical_misses() {
    let repositories = in_memory_repositories().await;
    repositories
        .memories
        .upsert(draft("数据库迁移统一使用 SeaORM"))
        .await
        .expect("写入语义记忆");
    repositories
        .memories
        .upsert(draft("偏好浅色主题"))
        .await
        .expect("写入无关记忆");
    let config = Arc::new(ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    config
        .set(ConfigWrite {
            config_key: KEY_MEMORY_SEMANTIC_ENABLED.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(true),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("启用语义检索");
    let retriever = HybridMemoryRetriever::new(
        repositories.memory_retriever.clone(),
        repositories.memories.clone(),
        config,
        Arc::new(KeywordEmbeddings),
    );
    let terms = query_terms("storage");
    let candidates = MemoryRetriever::retrieve(
        &retriever,
        MemoryQuery {
            scopes: recall_scopes("/project", "session"),
            terms: terms.clone(),
            limit: 5,
            include_pinned: true,
            now_ms: 1_700_000_000_000,
        },
    )
    .await
    .expect("混合检索");
    let semantic = candidates
        .iter()
        .find(|entry| entry.content.contains("SeaORM"))
        .expect("语义候选应被召回");
    assert!(
        semantic
            .semantic_score_permille
            .is_some_and(|score| score >= 900),
        "相关记忆应获得高语义分：{:?}",
        semantic.semantic_score_permille
    );
}

#[tokio::test]
async fn provider_memory_extractor_parses_and_redacts_drafts() {
    let provider = Arc::new(MockProvider::new(vec![ChatResponse {
        content: Some(
            r#"{"memories":[{"kind":"preference","content":"偏好 Rust，token sk-1234567890abcdef","importance":4}]}"#
                .to_owned(),
        ),
        ..ChatResponse::default()
    }]));
    let extractor = ProviderMemoryExtractor::new(provider);
    let messages = vec![MessageNode {
        id: "m1".to_owned(),
        session_id: "s1".to_owned(),
        parent_id: None,
        role: MessageRole::User,
        content: "我偏好 Rust".to_owned(),
        attachments: Vec::new(),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        created_at_ms: 1,
    }];
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let outcome = extractor
        .extract(MemoryExtractionInput {
            session_id: "s1",
            project_scope_id: "/project",
            model: "gpt-4o-mini",
            messages: &messages,
            cancel: rx,
        })
        .await
        .expect("记忆提炼");
    assert_eq!(outcome.drafts.len(), 1);
    let draft = &outcome.drafts[0];
    assert_eq!(draft.kind, MemoryKind::Preference);
    assert_eq!(draft.source, MemorySource::Auto);
    assert_eq!(draft.trust, MemoryTrust::Inferred);
    assert!(draft.content.contains("[REDACTED]"));
    assert!(!draft.content.contains("sk-1234567890abcdef"));
}
