//! Transport 故障注入集成测试：状态码分类、Retry-After、损坏 SSE、截断流与超大事件。

mod support;

use std::sync::Arc;

use oc_core::harness::{
    CancelToken, ChatProvider, HttpTransport, OpenAiChatConfig, OpenAiChatProvider, ProviderError,
    ProviderErrorKind, ProviderFuture, TransportError, TransportRequest, TransportResponse,
};
use oc_testkit::{FaultInjectingTransport, TransportFault, Trigger};

const MODEL: &str = "gpt-4o-mini";
const BASE_URL: &str = "http://localhost:1/v1";
const API_KEY: &str = "test-key";
const RETRY_AFTER_SECONDS: u64 = 2;
const OVERSIZED_SSE_BYTES: usize = 1_048_576 + 1;

struct NeverTransport;

impl HttpTransport for NeverTransport {
    fn send(
        &self,
        _request: TransportRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
        Box::pin(async { Err(TransportError::new("测试不应调用内部传输")) })
    }
}

fn provider_with(fault: TransportFault) -> (OpenAiChatProvider, Arc<FaultInjectingTransport>) {
    let transport = Arc::new(FaultInjectingTransport::new(
        Arc::new(NeverTransport),
        Trigger::Once(1),
        fault,
    ));
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new(API_KEY).with_base_url(BASE_URL),
        transport.clone() as Arc<dyn HttpTransport>,
    )
    .expect("创建测试适配器");
    (provider, transport)
}

#[tokio::test]
async fn http_429_with_retry_after_maps_to_rate_limited() {
    let (provider, transport) = provider_with(TransportFault::json_with_headers(
        429,
        vec![("retry-after".to_owned(), RETRY_AFTER_SECONDS.to_string())],
        r#"{"error":"rate limit"}"#,
    ));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(support::sample_request(MODEL, "hi"), cancel)
        .await
        .expect_err("429 必须失败");
    assert_eq!(
        error,
        ProviderError::RateLimited {
            retry_after_ms: Some(RETRY_AFTER_SECONDS * 1_000)
        }
    );
    assert_eq!(transport.injector().calls(), 1);
    assert_eq!(transport.injector().injections(), 1);
}

#[tokio::test]
async fn http_503_maps_to_transient_retryable_error() {
    let (provider, _) = provider_with(TransportFault::json(
        503,
        r#"{"error":"service unavailable"}"#,
    ));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(support::sample_request(MODEL, "hi"), cancel)
        .await
        .expect_err("503 必须失败");
    assert!(matches!(
        error,
        ProviderError::HttpStatus { status: 503, .. }
    ));
    assert_eq!(error.kind(), ProviderErrorKind::Transient);
    assert!(error.is_retryable());
}

#[tokio::test]
async fn connection_error_maps_to_provider_http_error() {
    let (provider, _) = provider_with(TransportFault::connection_error("connection refused"));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(support::sample_request(MODEL, "hi"), cancel)
        .await
        .expect_err("连接错误必须失败");
    assert!(
        matches!(&error, ProviderError::Http(message) if message.contains("connection refused"))
    );
    assert_eq!(error.kind(), ProviderErrorKind::Transient);
}

#[tokio::test]
async fn corrupted_sse_maps_to_protocol_error() {
    let body = "data: {\"choices\": [not-json}\n\n".as_bytes().to_vec();
    let (provider, _) = provider_with(TransportFault::sse(body));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(support::sample_request(MODEL, "hi"), cancel)
        .await
        .expect_err("损坏 SSE 必须失败");
    assert!(
        matches!(error, ProviderError::Protocol(_)),
        "实际错误：{error}"
    );
    assert_eq!(error.kind(), ProviderErrorKind::Protocol);
}

#[tokio::test]
async fn truncated_sse_stream_maps_to_stream_aborted() {
    let first_frame = "data: {\"choices\":[{\"delta\":{\"content\":\"部分\"}}]}\n\n"
        .as_bytes()
        .to_vec();
    let partial_frame = "data: {\"choices\":[{\"delta\":".as_bytes().to_vec();
    let (provider, _) = provider_with(TransportFault::abort_body(
        vec![first_frame, partial_frame],
        "注入的流中断",
    ));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(support::sample_request(MODEL, "hi"), cancel)
        .await
        .expect_err("截断流必须失败");
    assert_eq!(error.kind(), ProviderErrorKind::StreamAborted);
    assert!(
        matches!(&error, ProviderError::StreamAborted(message) if message.contains("注入的流中断")),
        "实际错误：{error}"
    );
}

#[tokio::test]
async fn oversized_sse_event_maps_to_protocol_error() {
    let mut body = Vec::from("data: ");
    body.extend(std::iter::repeat_n(b'a', OVERSIZED_SSE_BYTES));
    body.extend_from_slice(b"\n\n");
    let (provider, _) = provider_with(TransportFault::sse(body));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(support::sample_request(MODEL, "hi"), cancel)
        .await
        .expect_err("超大 SSE 事件必须失败");
    assert!(
        matches!(error, ProviderError::Protocol(_)),
        "实际错误：{error}"
    );
    assert!(error.to_string().contains("上限"), "实际错误：{error}");
}

#[tokio::test]
async fn hang_fault_returns_transport_error_when_cancel_preset() {
    let transport = FaultInjectingTransport::new(
        Arc::new(NeverTransport),
        Trigger::Always,
        TransportFault::Hang,
    );
    let request = TransportRequest {
        method: "POST".to_owned(),
        url: BASE_URL.to_owned(),
        headers: Default::default(),
        body: None,
        timeout_ms: None,
    };
    let (_tx, cancel) = tokio::sync::watch::channel(true);
    let error = match transport.send(request, cancel).await {
        Ok(_) => panic!("挂起在已取消信号下应立即返回取消"),
        Err(error) => error,
    };
    assert!(error.message().contains("取消"), "实际错误：{error}");
    assert_eq!(transport.injector().injections(), 1);
}
