//! Provider 重试策略与装饰器测试。

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use futures_util::stream;
use oc_core::harness::clock::ManualClock;
use oc_core::harness::execution::CancelToken;
use oc_core::harness::provider::{
    ChatProvider, ChatRequest, ExponentialBackoffRetry, MockProvider, ProviderError, ProviderEvent,
    ProviderFuture, ProviderStream, RetryPolicy, RetryingProvider,
};

struct FlakyProvider {
    failures: u32,
    calls: AtomicU32,
}

impl ChatProvider for FlakyProvider {
    fn stream(
        &self,
        request: ChatRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if call <= self.failures {
                return Err(ProviderError::Http("timeout".to_owned()));
            }
            let events: Vec<Result<ProviderEvent, ProviderError>> = vec![
                Ok(ProviderEvent::ResponseStarted {
                    model: request.model,
                }),
                Ok(ProviderEvent::TextDelta {
                    delta: "ok".to_owned(),
                }),
                Ok(ProviderEvent::ResponseCompleted {
                    finish_reason: None,
                }),
            ];
            Ok(Box::pin(stream::iter(events)) as ProviderStream)
        })
    }
}

#[test]
fn retry_policy_retries_only_retryable_errors_and_respects_retry_after() {
    let policy = ExponentialBackoffRetry::default();
    assert!(
        policy
            .delay_ms(0, &ProviderError::Http("timeout".to_owned()), 1)
            .is_some()
    );
    assert!(
        policy
            .delay_ms(0, &ProviderError::Auth("bad key".to_owned()), 1)
            .is_none()
    );
    assert_eq!(
        policy.delay_ms(
            0,
            &ProviderError::RateLimited {
                retry_after_ms: Some(250)
            },
            1
        ),
        Some(250)
    );
    assert!(
        policy
            .delay_ms(4, &ProviderError::Http("timeout".to_owned()), 1)
            .is_none()
    );
}

#[tokio::test]
async fn retrying_provider_retries_transient_error_and_succeeds() {
    let flaky = Arc::new(FlakyProvider {
        failures: 1,
        calls: AtomicU32::new(0),
    });
    let retrying = RetryingProvider::new(
        Arc::clone(&flaky) as Arc<dyn ChatProvider>,
        Arc::new(ExponentialBackoffRetry {
            max_attempts: 2,
            base_delay_ms: 0,
            max_delay_ms: 0,
        }),
        Arc::new(ManualClock::new(0)),
    );
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let response = retrying
        .complete(
            ChatRequest {
                model: "mock".to_owned(),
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
        .expect("重试后成功");
    assert_eq!(response.content.as_deref(), Some("ok"));
    assert_eq!(flaky.calls.load(Ordering::SeqCst), 2);

    let exhausted = MockProvider::new(Vec::new());
    let retrying = RetryingProvider::new(
        Arc::new(exhausted) as Arc<dyn ChatProvider>,
        Arc::new(ExponentialBackoffRetry::default()),
        Arc::new(ManualClock::new(0)),
    );
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    assert!(
        retrying
            .complete(
                ChatRequest {
                    model: "mock".to_owned(),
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
            .is_err()
    );
}
