//! 验证 Provider 核心端口：MockProvider 事件流与未配置占位实现。

use std::sync::Arc;

use futures_util::StreamExt;
use oc_core::harness::{
    ChatMessage, ChatProvider, ChatRequest, ChatResponse, MockProvider, ProviderError,
    ProviderEvent, ProviderToolCall, UnconfiguredProvider,
};
use serde_json::json;

#[tokio::test]
async fn mock_provider_streams_normalized_events_and_records_requests() {
    let scripted = ChatResponse {
        content: Some("完成".to_owned()),
        reasoning: Vec::new(),
        tool_calls: vec![ProviderToolCall {
            id: "call_1".to_owned(),
            name: "read_file".to_owned(),
            arguments: r#"{"path":"a.txt"}"#.to_owned(),
        }],
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
    };
    let provider = Arc::new(MockProvider::new(vec![scripted.clone(), scripted]));
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let request = ChatRequest {
        model: "mock".to_owned(),
        messages: vec![ChatMessage::user("你好")],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    let mut stream = provider
        .stream(request.clone(), cancel_rx.clone())
        .await
        .expect("MockProvider 返回事件流");
    let first = stream.next().await.expect("流非空").expect("首个事件成功");
    assert!(matches!(first, ProviderEvent::ResponseStarted { .. }));

    let response = provider
        .complete(request.clone(), cancel_rx)
        .await
        .expect("MockProvider 通过默认 complete 聚合响应");
    assert_eq!(response.content.as_deref(), Some("完成"));
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(provider.recorded_requests()[0], request);
}

#[tokio::test]
async fn unconfigured_provider_reports_not_configured() {
    let provider = UnconfiguredProvider;
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let error = provider
        .stream(
            ChatRequest {
                model: "test".to_owned(),
                messages: Vec::new(),
                tools: Vec::new(),
                structured_output: None,
                prompt_cache: None,
                max_output_tokens: None,
                reasoning_effort: None,
            },
            cancel_rx,
        )
        .await
        .err()
        .expect("未配置 Provider 必须失败");
    assert!(matches!(error, ProviderError::NotConfigured));
    assert!(!provider.is_configured());

    let serialized = serde_json::to_value(ChatResponse::default()).expect("序列化默认响应");
    assert_eq!(serialized["tool_calls"], json!([]));
}
