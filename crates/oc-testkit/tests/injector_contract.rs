//! FaultInjector 契约测试：触发规则、计数与 Provider 装饰器基本语义。

mod support;

use std::sync::Arc;

use oc_core::harness::{
    ChatProvider, MockProvider, ProviderError, ProviderErrorKind, collect_response,
};
use oc_testkit::{FaultInjectingProvider, FaultInjector, ProviderFault, Trigger};

const MODEL: &str = "gpt-4o-mini";

#[test]
fn trigger_once_first_and_always_semantics() {
    let once = FaultInjector::new(Trigger::Once(2));
    assert!(!once.should_inject());
    assert!(once.should_inject());
    assert!(!once.should_inject());
    assert_eq!(once.calls(), 3);
    assert_eq!(once.injections(), 1);
    assert_eq!(once.trigger(), Trigger::Once(2));

    let first = FaultInjector::new(Trigger::First(2));
    assert!(first.should_inject());
    assert!(first.should_inject());
    assert!(!first.should_inject());
    assert_eq!(first.calls(), 3);
    assert_eq!(first.injections(), 2);

    let always = FaultInjector::new(Trigger::Always);
    assert!(always.should_inject());
    assert!(always.should_inject());
    assert_eq!(always.calls(), 2);
    assert_eq!(always.injections(), 2);
}

#[tokio::test]
async fn provider_error_fault_returns_once_then_delegates_to_inner() {
    let inner = Arc::new(MockProvider::new(vec![support::final_response("恢复成功")]));
    let provider = Arc::new(FaultInjectingProvider::new(
        inner,
        Trigger::Once(1),
        ProviderFault::rate_limited(Some(10)),
    ));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let request = support::sample_request(MODEL, "你好");
    let error = provider
        .complete(request.clone(), cancel.clone())
        .await
        .expect_err("首次调用应注入限流");
    assert!(matches!(
        error,
        ProviderError::RateLimited {
            retry_after_ms: Some(10)
        }
    ));
    let response = provider
        .complete(request, cancel)
        .await
        .expect("第二次应透传内部 Provider");
    assert_eq!(response.content.as_deref(), Some("恢复成功"));
    assert_eq!(provider.injector().calls(), 2);
    assert_eq!(provider.injector().injections(), 1);
}

#[tokio::test]
async fn provider_abort_stream_after_emits_stream_aborted_error() {
    let inner = Arc::new(MockProvider::new(vec![support::final_response("完整答案")]));
    let provider = Arc::new(FaultInjectingProvider::new(
        inner,
        Trigger::Once(1),
        ProviderFault::AbortStreamAfter { events: 2 },
    ));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let stream = provider
        .stream(support::sample_request(MODEL, "你好"), cancel)
        .await
        .expect("流应建立");
    let error = collect_response(stream).await.expect_err("流应中断");
    assert_eq!(error.kind(), ProviderErrorKind::StreamAborted);
    assert!(matches!(error, ProviderError::StreamAborted(message) if message.contains("注入")));
}

#[tokio::test]
async fn provider_hang_returns_cancelled_when_cancel_preset() {
    let inner = Arc::new(MockProvider::new(Vec::new()));
    let provider = Arc::new(FaultInjectingProvider::new(
        inner,
        Trigger::Always,
        ProviderFault::Hang,
    ));
    let (_tx, cancel) = tokio::sync::watch::channel(true);
    let error = provider
        .complete(support::sample_request(MODEL, "你好"), cancel)
        .await
        .expect_err("挂起在已取消信号下应立即返回取消");
    assert_eq!(error, ProviderError::Cancelled);
    provider.entered().await;
    assert_eq!(provider.injector().injections(), 1);
}

#[test]
fn provider_fault_constructors_map_to_expected_error_variants() {
    assert!(matches!(
        ProviderFault::overloaded(Some(5)),
        ProviderFault::Error(ProviderError::Overloaded {
            retry_after_ms: Some(5),
            attempts: 1
        })
    ));
    assert!(matches!(
        ProviderFault::timeout(),
        ProviderFault::Error(ProviderError::Timeout(_))
    ));
    assert!(matches!(
        ProviderFault::cancelled(),
        ProviderFault::Error(ProviderError::Cancelled)
    ));
    assert!(matches!(
        ProviderFault::http_status(502, "bad gateway"),
        ProviderFault::Error(ProviderError::HttpStatus { status: 502, .. })
    ));
}
