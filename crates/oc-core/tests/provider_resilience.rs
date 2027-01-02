//! Provider 弹性集成测试：装饰器顺序、限流、熔断、流式失败与配置种子。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::stream;
use oc_core::config_system::{
    ConfigError, ConfigFilter, ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator,
    EffectiveScope, KEY_PROVIDER_RATE_LIMIT_DIMENSIONS,
};
use oc_core::harness::clock::{Clock, ManualClock};
use oc_core::harness::execution::CancelToken;
use oc_core::harness::provider::{
    ChatProvider, ChatRequest, ChatResponse, CircuitBreakerSettings, ProviderError, ProviderEvent,
    ProviderFuture, ProviderIdentity, ProviderProtocol, ProviderResilienceSettings, ProviderStream,
    RateLimitDimension, RateLimitSettings, RetrySettings, build_resilient_provider,
    collect_response,
};
use oc_core::{RuntimeConfig, RuntimeConfigError, SqliteDatabase};
use serde_json::json;

enum ScriptedReply {
    Ok(ChatResponse),
    Error(ProviderError),
    StreamError(ProviderError),
    Pending,
}

struct ScriptedProvider {
    replies: Mutex<VecDeque<ScriptedReply>>,
    calls: AtomicU32,
}

impl ScriptedProvider {
    fn new(replies: Vec<ScriptedReply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            calls: AtomicU32::new(0),
        }
    }

    fn calls(&self) -> u32 {
        self.calls.load(Ordering::SeqCst)
    }

    fn lock_replies(&self) -> std::sync::MutexGuard<'_, VecDeque<ScriptedReply>> {
        self.replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl ChatProvider for ScriptedProvider {
    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            let reply = self
                .lock_replies()
                .pop_front()
                .ok_or_else(|| ProviderError::Protocol("脚本响应已耗尽".to_owned()))?;
            match reply {
                ScriptedReply::Ok(response) => Ok(response_stream(request.model, response)),
                ScriptedReply::Error(error) => Err(error),
                ScriptedReply::StreamError(error) => {
                    let events: Vec<Result<ProviderEvent, ProviderError>> = vec![
                        Ok(ProviderEvent::ResponseStarted {
                            model: request.model,
                        }),
                        Err(error),
                    ];
                    Ok(Box::pin(stream::iter(events)) as ProviderStream)
                }
                ScriptedReply::Pending => {
                    std::future::pending::<Result<ProviderStream, ProviderError>>().await
                }
            }
        })
    }
}

fn response_stream(model: String, response: ChatResponse) -> ProviderStream {
    let mut events: Vec<Result<ProviderEvent, ProviderError>> =
        vec![Ok(ProviderEvent::ResponseStarted { model })];
    if let Some(content) = response.content {
        events.push(Ok(ProviderEvent::TextDelta { delta: content }));
    }
    events.push(Ok(ProviderEvent::UsageReported {
        usage: response.usage,
    }));
    events.push(Ok(ProviderEvent::ResponseCompleted {
        finish_reason: None,
    }));
    Box::pin(stream::iter(events))
}

fn request() -> ChatRequest {
    ChatRequest {
        model: "gpt-4o-mini".to_owned(),
        messages: Vec::new(),
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

fn success(content: &str) -> ScriptedReply {
    ScriptedReply::Ok(ChatResponse {
        content: Some(content.to_owned()),
        ..ChatResponse::default()
    })
}

fn identity() -> ProviderIdentity {
    ProviderIdentity::new(ProviderProtocol::OpenAiChat, "credential:test")
}

fn base_settings() -> ProviderResilienceSettings {
    ProviderResilienceSettings {
        retry: RetrySettings {
            max_attempts: 0,
            base_delay_ms: 0,
            max_delay_ms: 0,
        },
        rate_limit: RateLimitSettings {
            enabled: false,
            ..RateLimitSettings::default()
        },
        circuit_breaker: CircuitBreakerSettings {
            enabled: true,
            failure_threshold: 1,
            open_duration_ms: 100,
            half_open_max_calls: 1,
            half_open_success_threshold: 1,
        },
    }
}

fn manual_clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(0))
}

#[tokio::test]
async fn resilient_provider_retries_inside_circuit_and_opens_on_exhaustion() {
    let mut settings = base_settings();
    settings.retry.max_attempts = 1;
    let clock = manual_clock();
    let scripted = Arc::new(ScriptedProvider::new(vec![
        ScriptedReply::Error(ProviderError::Http("timeout".to_owned())),
        ScriptedReply::Error(ProviderError::Http("timeout".to_owned())),
        success("恢复"),
    ]));
    let provider = build_resilient_provider(
        Arc::clone(&scripted) as Arc<dyn ChatProvider>,
        identity(),
        &settings,
        clock.clone() as Arc<dyn Clock>,
    )
    .expect("装配弹性 Provider");
    let (_tx, rx) = tokio::sync::watch::channel(false);

    let error = provider
        .complete(request(), rx.clone())
        .await
        .expect_err("重试耗尽");
    assert!(matches!(error, ProviderError::Http(_)));
    assert_eq!(scripted.calls(), 2, "一次逻辑调用只重试一次");

    let blocked = provider
        .complete(request(), rx.clone())
        .await
        .expect_err("熔断已打开");
    assert!(matches!(
        blocked,
        ProviderError::CircuitOpen {
            retry_after_ms: Some(_)
        }
    ));
    assert_eq!(scripted.calls(), 2, "熔断拒绝不得触达内部 Provider");

    clock.advance_ms(100);
    let recovered = provider
        .complete(request(), rx)
        .await
        .expect("半开探测成功");
    assert_eq!(recovered.content.as_deref(), Some("恢复"));
    assert_eq!(scripted.calls(), 3);
}

#[tokio::test]
async fn rate_limit_runs_before_retry_and_does_not_consume_inner_calls() {
    let mut settings = base_settings();
    settings.retry.max_attempts = 3;
    settings.circuit_breaker.enabled = false;
    settings.rate_limit.enabled = true;
    settings.rate_limit.dimensions = vec![RateLimitDimension::Global];
    settings.rate_limit.max_requests_per_second = 1;
    settings.rate_limit.burst_size = 1;
    settings.rate_limit.max_wait_ms = 0;
    let clock = manual_clock();
    let scripted = Arc::new(ScriptedProvider::new(vec![success("一"), success("二")]));
    let provider = build_resilient_provider(
        Arc::clone(&scripted) as Arc<dyn ChatProvider>,
        identity(),
        &settings,
        clock.clone() as Arc<dyn Clock>,
    )
    .expect("装配弹性 Provider");
    let (_tx, rx) = tokio::sync::watch::channel(false);

    provider
        .complete(request(), rx.clone())
        .await
        .expect("首个调用通过");
    let limited = provider
        .complete(request(), rx.clone())
        .await
        .expect_err("突发耗尽由限流器拒绝");
    assert!(matches!(
        limited,
        ProviderError::RateLimited {
            retry_after_ms: Some(_)
        }
    ));
    assert_eq!(scripted.calls(), 1, "限流拒绝不得进入重试或内部 Provider");

    let (_cancel_tx, cancelled_rx) = tokio::sync::watch::channel(true);
    let cancelled = provider
        .complete(request(), cancelled_rx)
        .await
        .expect_err("预取消必须立即返回");
    assert!(matches!(cancelled, ProviderError::Cancelled));
    assert_eq!(scripted.calls(), 1);

    clock.advance_ms(1_000);
    let next = provider
        .complete(request(), rx)
        .await
        .expect("补充令牌后通过");
    assert_eq!(next.content.as_deref(), Some("二"));
    assert_eq!(scripted.calls(), 2);
}

#[tokio::test]
async fn stream_error_opens_circuit_without_retry_after_partial_output() {
    let mut settings = base_settings();
    settings.retry.max_attempts = 3;
    let clock = manual_clock();
    let scripted = Arc::new(ScriptedProvider::new(vec![
        ScriptedReply::StreamError(ProviderError::Http("stream broken".to_owned())),
        success("恢复"),
    ]));
    let provider = build_resilient_provider(
        Arc::clone(&scripted) as Arc<dyn ChatProvider>,
        identity(),
        &settings,
        clock.clone() as Arc<dyn Clock>,
    )
    .expect("装配弹性 Provider");
    let (_tx, rx) = tokio::sync::watch::channel(false);

    let stream = provider
        .stream(request(), rx.clone())
        .await
        .expect("流已建立");
    let error = collect_response(stream).await.expect_err("流内错误");
    assert!(matches!(error, ProviderError::Http(_)));
    assert_eq!(scripted.calls(), 1, "流已开始后不得重试");

    let blocked = match provider.stream(request(), rx.clone()).await {
        Ok(_) => panic!("流内失败应触发熔断"),
        Err(error) => error,
    };
    assert!(matches!(blocked, ProviderError::CircuitOpen { .. }));
    assert_eq!(scripted.calls(), 1);

    clock.advance_ms(100);
    let response = provider
        .complete(request(), rx)
        .await
        .expect("冷却后半开恢复");
    assert_eq!(response.content.as_deref(), Some("恢复"));
}

#[tokio::test]
async fn auth_error_does_not_open_circuit() {
    let mut settings = base_settings();
    settings.retry.max_attempts = 3;
    let clock = manual_clock();
    let scripted = Arc::new(ScriptedProvider::new(vec![
        ScriptedReply::Error(ProviderError::Auth("bad key".to_owned())),
        success("继续可用"),
    ]));
    let provider = build_resilient_provider(
        Arc::clone(&scripted) as Arc<dyn ChatProvider>,
        identity(),
        &settings,
        clock as Arc<dyn Clock>,
    )
    .expect("装配弹性 Provider");
    let (_tx, rx) = tokio::sync::watch::channel(false);

    let error = provider
        .complete(request(), rx.clone())
        .await
        .expect_err("认证错误不重试");
    assert!(matches!(error, ProviderError::Auth(_)));
    assert_eq!(scripted.calls(), 1);
    let response = provider
        .complete(request(), rx)
        .await
        .expect("认证错误不应打开熔断");
    assert_eq!(response.content.as_deref(), Some("继续可用"));
}

#[tokio::test]
async fn dropping_inflight_half_open_probe_reopens_circuit_without_leaking_slot() {
    let settings = base_settings();
    let clock = manual_clock();
    let scripted = Arc::new(ScriptedProvider::new(vec![
        ScriptedReply::Error(ProviderError::Http("down".to_owned())),
        ScriptedReply::Pending,
    ]));
    let provider = build_resilient_provider(
        Arc::clone(&scripted) as Arc<dyn ChatProvider>,
        identity(),
        &settings,
        clock.clone() as Arc<dyn Clock>,
    )
    .expect("装配弹性 Provider");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    provider
        .complete(request(), rx.clone())
        .await
        .expect_err("首次失败打开熔断");
    clock.advance_ms(100);

    let mut pending = provider.stream(request(), rx.clone());
    tokio::select! {
        biased;
        _ = &mut pending => panic!("Pending Provider 不应完成"),
        _ = tokio::task::yield_now() => {}
    }
    drop(pending);

    let blocked = match provider.stream(request(), rx).await {
        Ok(_) => panic!("丢弃半开探测后应保守重开熔断"),
        Err(error) => error,
    };
    assert!(matches!(
        blocked,
        ProviderError::CircuitOpen {
            retry_after_ms: Some(100)
        }
    ));
    assert_eq!(scripted.calls(), 2);
}

#[tokio::test]
async fn provider_resilience_seeds_and_runtime_validation_are_wired() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let definitions = service
        .list_definitions(ConfigFilter {
            category: Some("provider".to_owned()),
            tag: Some("resilience".to_owned()),
        })
        .await
        .expect("查询弹性配置定义");
    assert_eq!(definitions.len(), 13, "应包含 13 条 Provider 弹性配置种子");

    let invalid_write = service
        .set(ConfigWrite {
            config_key: KEY_PROVIDER_RATE_LIMIT_DIMENSIONS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(["global", "unknown"]),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect_err("非法维度必须在配置写入时拒绝");
    assert!(matches!(invalid_write, ConfigError::InvalidValue(_)));

    service
        .set(ConfigWrite {
            config_key: KEY_PROVIDER_RATE_LIMIT_DIMENSIONS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!([]),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("空数组通过基础类型校验");
    let invalid_runtime = RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect_err("启用限流时空维度必须在运行时校验失败");
    assert!(matches!(
        invalid_runtime,
        RuntimeConfigError::ProviderResilience(_)
    ));

    service
        .set(ConfigWrite {
            config_key: KEY_PROVIDER_RATE_LIMIT_DIMENSIONS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(["global", "model"]),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入合法维度");
    let runtime = RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect("合法配置可解析");
    assert_eq!(
        runtime.provider_resilience.rate_limit.dimensions,
        vec![RateLimitDimension::Global, RateLimitDimension::Model]
    );
}
