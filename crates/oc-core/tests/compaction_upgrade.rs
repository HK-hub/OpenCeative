//! 压缩 P1 测试：结构化摘要、独立摘要模型配置、Pre/PostCompact Hook。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::RuntimeConfig;
use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_HARNESS_COMPACTION_MODEL,
};
use oc_core::domain::models::MessageDraft;
use oc_core::harness::compaction::{ProviderSummaryGenerator, SummaryGenerator, SummaryInput};
use oc_core::harness::hooks::{HookEvent, RecordingHook};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, ChatResponse, Harness, HarnessSettings, MockProvider,
    StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, EventKind, MessageRole};
use serde_json::json;

#[tokio::test]
async fn structured_summary_is_normalized_to_markdown_sections() {
    let content = json!({
        "goal": "完成核心运行时",
        "decisions": ["统一 LoopRuntime", "事件订阅走持久事件"],
        "files": ["crates/oc-core/src/harness/driver/runtime.rs"],
        "commands": ["cargo test --workspace"],
        "open_questions": ["模型 delta 事件"],
        "next_steps": ["补齐 P1"]
    })
    .to_string();
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![ChatResponse {
        content: Some(content),
        finish_reason: Some("stop".to_owned()),
        ..ChatResponse::default()
    }]));
    let generator = ProviderSummaryGenerator::new(provider);
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let output = generator
        .summarize(
            SummaryInput {
                model: "summary-model".to_owned(),
                transcript: "用户：继续".to_owned(),
                instructions: None,
            },
            cancel,
        )
        .await
        .expect("摘要生成");
    assert!(output.summary.contains("## 目标与约束"));
    assert!(output.summary.contains("## 已确认决策"));
    assert!(output.summary.contains("## 关键文件"));
    assert!(output.summary.contains("统一 LoopRuntime"));
}

#[tokio::test]
async fn compaction_model_config_resolves_from_session_scope() {
    let repositories = common::in_memory_repositories().await;
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    config
        .set(ConfigWrite {
            config_key: KEY_HARNESS_COMPACTION_MODEL.to_owned(),
            scope_type: ConfigScopeType::Session,
            scope_id: "session-1".to_owned(),
            value: json!("summary-model"),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入摘要模型");
    let resolved = RuntimeConfig::resolve(
        &config,
        &EffectiveScope {
            session_id: Some("session-1".to_owned()),
            ..EffectiveScope::default()
        },
    )
    .await
    .expect("解析配置");
    assert_eq!(
        resolved.settings.compaction_model.as_deref(),
        Some("summary-model")
    );
}

fn compact_settings() -> HarnessSettings {
    HarnessSettings {
        auto_compact: true,
        background_compaction: false,
        context_window_tokens: 1_000,
        reserve_tokens: 100,
        keep_recent_tokens: 20,
        max_compaction_input_chars: 8_000,
        ..HarnessSettings::default()
    }
}

async fn seed_long_history(repositories: &oc_core::Repositories, session_id: &str) {
    let long_old = "旧".repeat(200);
    for (role, content) in [
        (MessageRole::User, format!("旧问题：{long_old}")),
        (MessageRole::Assistant, format!("旧回答：{long_old}")),
        (MessageRole::User, "保留消息".to_owned()),
        (MessageRole::Assistant, "保留回答".to_owned()),
    ] {
        repositories
            .messages
            .append_message(MessageDraft::text(session_id, role, content))
            .await
            .expect("写入历史消息");
    }
}

#[tokio::test]
async fn precompact_block_skips_auto_compaction() {
    let root = temp_root("oc-precompact-block");
    let (repositories, session_id) = setup_session(&root).await;
    seed_long_history(&repositories, &session_id).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        compact_settings(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    harness.hooks.register(Arc::new(RecordingHook::new(
        "compact-guard",
        Some(HookEvent::PreCompact),
        "禁止压缩",
    )));
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "继续".to_owned(), cancel)
        .await
        .expect("turn 完成");
    assert_eq!(result.model_calls, 1, "压缩被阻断时应直接调用模型");
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(
        events
            .events
            .iter()
            .all(|event| event.kind != EventKind::ContextCompacted),
        "阻断后不得写入压缩事件"
    );
}

#[tokio::test]
async fn pre_and_post_compact_hooks_observe_successful_compaction() {
    let root = temp_root("oc-compact-hooks");
    let (repositories, session_id) = setup_session(&root).await;
    seed_long_history(&repositories, &session_id).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("历史摘要"),
        final_response("完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        compact_settings(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let observer = Arc::new(RecordingHook::new("compact-observer", None, ""));
    harness.hooks.register(observer.clone());
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "继续".to_owned(), cancel)
        .await
        .expect("turn 完成");
    let events = observer.events();
    assert!(events.contains(&HookEvent::PreCompact));
    assert!(events.contains(&HookEvent::PostCompact));
    let stored = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(
        stored
            .events
            .iter()
            .any(|event| event.kind == EventKind::ContextCompacted)
    );
}
