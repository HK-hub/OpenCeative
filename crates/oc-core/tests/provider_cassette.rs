//! Provider 级 cassette 录制、回放、文件存储与错误语义测试。

mod common;

use std::sync::Arc;

use common::temp_root;
use oc_core::harness::{
    CASSETTE_VERSION, CassetteError, CassetteId, CassetteProvider, CassetteStore, ChatMessage,
    ChatProvider, ChatRequest, ChatResponse, FileCassetteStore, InMemoryCassetteStore,
    MockProvider, ProviderError, ProviderToolCall, ReasoningBlock, TokenUsage,
};

fn sample_response() -> ChatResponse {
    ChatResponse {
        content: Some("完成".to_owned()),
        reasoning: vec![ReasoningBlock::text("先计划").with_provider_item_id("rs_1")],
        tool_calls: vec![ProviderToolCall {
            id: "call_1".to_owned(),
            name: "read_file".to_owned(),
            arguments: r#"{"path":"a.txt"}"#.to_owned(),
        }],
        usage: TokenUsage {
            input_tokens: 12,
            output_tokens: 5,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        structured_output: None,
        finish_reason: None,
    }
}

fn sample_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![
            ChatMessage::system("系统提示"),
            ChatMessage::user("读取文件"),
        ],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

#[tokio::test]
async fn cassette_records_and_replays_events_reasoning_tools_and_usage() {
    let store = Arc::new(InMemoryCassetteStore::new());
    let id = CassetteId::new("basic").expect("合法标识");
    let inner = Arc::new(MockProvider::new(vec![sample_response()]));
    let recorder = CassetteProvider::record(
        store.clone(),
        id.clone(),
        inner.clone() as Arc<dyn ChatProvider>,
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let recorded = recorder
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect("录制成功");
    assert_eq!(recorded.content.as_deref(), Some("完成"));
    assert_eq!(recorded.reasoning[0].text, "先计划");
    assert_eq!(recorded.tool_calls[0].id, "call_1");
    assert_eq!(recorded.usage.input_tokens, 12);

    let raw = store
        .load(&id)
        .await
        .expect("读取 cassette")
        .expect("cassette 存在");
    let json = serde_json::to_string(&raw).expect("序列化 cassette");
    assert!(!json.to_ascii_lowercase().contains("api_key"));
    assert!(!json.to_ascii_lowercase().contains("authorization"));
    assert_eq!(raw.version, CASSETTE_VERSION);

    let replay = CassetteProvider::replay(store.clone(), id)
        .await
        .expect("创建回放");
    assert_eq!(replay.remaining(), 1);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let replayed = replay
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect("回放成功");
    assert_eq!(replayed, recorded);
    replay.verify_consumed().expect("全部交互已消费");
    assert_eq!(replay.remaining(), 0);
}

#[tokio::test]
async fn cassette_request_mismatch_does_not_consume_interaction() {
    let store = Arc::new(InMemoryCassetteStore::new());
    let id = CassetteId::new("mismatch").expect("合法标识");
    let inner = Arc::new(MockProvider::new(vec![sample_response()]));
    let recorder =
        CassetteProvider::record(store.clone(), id.clone(), inner as Arc<dyn ChatProvider>);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    recorder
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect("录制成功");

    let replay = CassetteProvider::replay(store, id).await.expect("创建回放");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = replay
        .complete(sample_request("other-model"), rx)
        .await
        .expect_err("请求不匹配必须失败");
    assert!(matches!(error, ProviderError::Cassette(_)));
    assert!(error.to_string().contains("不匹配"));
    assert_eq!(replay.remaining(), 1, "不匹配请求不消费录制交互");
    assert_eq!(replay.verify_consumed(), Err(CassetteError::Unplayed(1)));
}

#[tokio::test]
async fn cassette_records_failure_kind_without_raw_error_message() {
    let store = Arc::new(InMemoryCassetteStore::new());
    let id = CassetteId::new("failure").expect("合法标识");
    let inner = Arc::new(MockProvider::new(Vec::new()));
    let recorder =
        CassetteProvider::record(store.clone(), id.clone(), inner as Arc<dyn ChatProvider>);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let original = recorder
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect_err("空 Mock 必须失败");
    assert!(matches!(original, ProviderError::Protocol(_)));

    let raw = store.load(&id).await.expect("读取").expect("存在");
    let json = serde_json::to_string(&raw).expect("序列化");
    assert!(json.contains("\"protocol\""));
    assert!(!json.contains("MockProvider 响应已耗尽"));

    let replay = CassetteProvider::replay(store, id).await.expect("创建回放");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let replayed = replay
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect_err("回放错误");
    assert!(matches!(replayed, ProviderError::Protocol(_)));
    assert!(replayed.to_string().contains("回放记录"));
    replay.verify_consumed().expect("失败交互已消费");
}

#[tokio::test]
async fn file_cassette_store_roundtrips_across_instances() {
    let root = temp_root("opencreative-cassette-store");
    let id = CassetteId::new("persisted").expect("合法标识");
    let writer = FileCassetteStore::new(&root);
    let store: Arc<dyn CassetteStore> = Arc::new(FileCassetteStore::new(&root));
    let inner = Arc::new(MockProvider::new(vec![sample_response()]));
    let recorder = CassetteProvider::record(store.clone(), id.clone(), inner);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    recorder
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect("录制到文件");

    let reader = FileCassetteStore::new(&root);
    let loaded = reader.load(&id).await.expect("读取文件").expect("文件存在");
    assert_eq!(loaded.id, "persisted");
    let path = writer.root().join("persisted.json");
    assert!(path.exists());

    let replay = CassetteProvider::replay(store, id)
        .await
        .expect("从文件回放");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    replay
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect("回放成功");
}

#[tokio::test]
async fn cassette_rejects_path_traversal_unknown_version_and_id_mismatch() {
    assert!(matches!(
        CassetteId::new("../escape"),
        Err(CassetteError::InvalidId(_))
    ));
    assert!(matches!(
        CassetteId::new("nested/escape"),
        Err(CassetteError::InvalidId(_))
    ));

    let root = temp_root("opencreative-cassette-invalid");
    let store = FileCassetteStore::new(&root);
    let id = CassetteId::new("invalid").expect("合法标识");
    tokio::fs::create_dir_all(&root).await.expect("创建目录");
    tokio::fs::write(
        root.join("invalid.json"),
        serde_json::to_vec(&serde_json::json!({
            "version": 99,
            "id": "invalid",
            "interactions": []
        }))
        .expect("序列化"),
    )
    .await
    .expect("写入非法版本");
    assert!(matches!(
        store.load(&id).await,
        Err(CassetteError::UnsupportedVersion { found: 99, .. })
    ));

    tokio::fs::write(
        root.join("invalid.json"),
        serde_json::to_vec(&serde_json::json!({
            "version": CASSETTE_VERSION,
            "id": "other",
            "interactions": []
        }))
        .expect("序列化"),
    )
    .await
    .expect("写入错误标识");
    assert!(matches!(
        store.load(&id).await,
        Err(CassetteError::IdMismatch { .. })
    ));
}

#[tokio::test]
async fn cassette_replay_honors_pre_cancelled_token() {
    let store = Arc::new(InMemoryCassetteStore::new());
    let id = CassetteId::new("cancel").expect("合法标识");
    let inner = Arc::new(MockProvider::new(vec![sample_response()]));
    let recorder =
        CassetteProvider::record(store.clone(), id.clone(), inner as Arc<dyn ChatProvider>);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    recorder
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect("录制成功");
    let replay = CassetteProvider::replay(store, id).await.expect("创建回放");
    let (_tx, rx) = tokio::sync::watch::channel(true);
    let error = replay
        .complete(sample_request("gpt-4o-mini"), rx)
        .await
        .expect_err("预取消必须失败");
    assert!(matches!(error, ProviderError::Cancelled));
    assert_eq!(replay.remaining(), 1);
}
