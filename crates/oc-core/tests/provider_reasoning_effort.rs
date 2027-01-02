//! 推理强度透传测试：`ChatRequest.reasoning_effort` 按协议映射到厂商 wire 字段。

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures_util::stream;
use oc_core::harness::{
    AnthropicConfig, AnthropicMessagesProvider, ByteStream, CancelToken, ChatMessage, ChatProvider,
    ChatRequest, HttpTransport, OpenAiChatConfig, OpenAiChatProvider, OpenAiResponsesConfig,
    OpenAiResponsesProvider, ProviderFuture, TransportError, TransportRequest, TransportResponse,
};
use serde_json::{Value, json};

type Recorded = Arc<Mutex<Option<Value>>>;

struct RecordingTransport(Recorded);

impl HttpTransport for RecordingTransport {
    fn send(
        &self,
        request: TransportRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
        *self.0.lock().unwrap_or_else(|poison| poison.into_inner()) = request.body;
        let body: ByteStream = Box::pin(stream::iter(vec![Ok(Bytes::from_static(
            b"{\"error\":{\"message\":\"stop\"}}",
        ))]));
        Box::pin(async move {
            Ok(TransportResponse {
                status: 500,
                headers: Default::default(),
                body,
            })
        })
    }
}

fn request(effort: Option<&str>) -> ChatRequest {
    request_for("gpt-5", effort)
}

fn request_for(model: &str, effort: Option<&str>) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![ChatMessage::user("hi")],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: effort.map(str::to_owned),
    }
}

#[tokio::test]
async fn anthropic_maps_reasoning_effort_to_adaptive_thinking_and_output_effort() {
    for (effort, expected) in [
        (None, None),
        (Some("minimal"), Some("low")),
        (Some("low"), Some("low")),
        (Some("medium"), Some("medium")),
        (Some("high"), Some("high")),
        (Some("xhigh"), Some("xhigh")),
    ] {
        let recorded: Recorded = Arc::new(Mutex::new(None));
        let provider = AnthropicMessagesProvider::with_transport(
            AnthropicConfig::new("test-key").with_base_url("http://localhost:1"),
            Arc::new(RecordingTransport(Arc::clone(&recorded))),
        )
        .expect("创建 Anthropic 适配器");
        let (_tx, rx) = tokio::sync::watch::channel(false);
        let _ = provider
            .complete(request_for("claude-sonnet-5-6", effort), rx)
            .await;
        let body = recorded_body(&recorded);
        assert_eq!(
            body.pointer("/thinking/type").and_then(Value::as_str),
            expected.map(|_| "adaptive"),
            "effort={effort:?}"
        );
        assert_eq!(
            body.pointer("/thinking/display").and_then(Value::as_str),
            expected.map(|_| "summarized"),
            "effort={effort:?}"
        );
        assert_eq!(
            body.pointer("/output_config/effort")
                .and_then(Value::as_str),
            expected,
            "effort={effort:?}"
        );
    }
}

#[tokio::test]
async fn anthropic_rejects_unknown_reasoning_effort_before_transport() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = AnthropicMessagesProvider::with_transport(
        AnthropicConfig::new("test-key").with_base_url("http://localhost:1"),
        Arc::new(RecordingTransport(Arc::clone(&recorded))),
    )
    .expect("创建 Anthropic 适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(request_for("claude-sonnet-5-6", Some("turbo")), rx)
        .await
        .expect_err("未知推理强度必须失败");
    assert!(error.to_string().contains("不支持的 Anthropic 推理强度"));
    assert!(recorded_body_optional(&recorded).is_none());
}

fn recorded_body_optional(recorded: &Recorded) -> Option<Value> {
    recorded
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
}

fn recorded_body(recorded: &Recorded) -> Value {
    recorded
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
        .expect("应记录请求体")
}

#[tokio::test]
async fn openai_chat_maps_reasoning_effort_only_when_present() {
    for (effort, expected) in [(Some("high"), Some(json!("high"))), (None, None)] {
        let recorded: Recorded = Arc::new(Mutex::new(None));
        let provider = OpenAiChatProvider::with_transport(
            OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
            Arc::new(RecordingTransport(Arc::clone(&recorded))),
        )
        .expect("创建适配器");
        let (_tx, rx) = tokio::sync::watch::channel(false);
        let _ = provider.complete(request(effort), rx).await;
        let body = recorded_body(&recorded);
        assert_eq!(body.get("reasoning_effort").cloned(), expected);
    }
}

#[tokio::test]
async fn openai_responses_maps_reasoning_effort_to_reasoning_object() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = OpenAiResponsesProvider::with_transport(
        OpenAiResponsesConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(RecordingTransport(Arc::clone(&recorded))),
    )
    .expect("创建适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let _ = provider.complete(request(Some("medium")), rx).await;
    let body = recorded_body(&recorded);
    assert_eq!(
        body.get("reasoning").cloned(),
        Some(json!({"effort": "medium"}))
    );
}
