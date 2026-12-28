//! Provider 弹性与成本治理白盒测试：限流、熔断、成本估算与配置校验。

use std::sync::Arc;
use std::time::Duration;

use crate::domain::models::{CostQuery, ModelCallKind};
use crate::harness::clock::{ManualClock, SystemClock};
use crate::harness::provider::{
    AtomicCircuitBreaker, CatalogCostCalculator, CircuitBreaker, CircuitBreakerSettings,
    CircuitBreakerState, CircuitKey, CircuitOutcome, CostCalculator, CostLedger, CostRecordRequest,
    CostRecorder, CostSource, GovernorRateLimiter, InMemoryCostLedger, ModelCapabilities,
    ModelCatalog, ModelDescriptor, ProviderIdentity, ProviderProtocol, ProviderResilienceSettings,
    ProviderResilienceSettingsError, RateLimitDimension, RateLimitKey, RateLimitSettings,
    RateLimiter, RetrySettings, StaticModelCatalog, TokenUsage,
};
use crate::harness::telemetry::InMemoryTelemetry;
use crate::harness::telemetry::TelemetrySink;

fn identity() -> ProviderIdentity {
    ProviderIdentity::new(ProviderProtocol::OpenAiChat, "credential:test")
}

fn one_key() -> RateLimitKey {
    RateLimitKey::new("global")
}

fn rate_settings(rate: u32, burst: u32, max_wait_ms: u64) -> RateLimitSettings {
    RateLimitSettings {
        enabled: true,
        max_requests_per_second: rate,
        burst_size: burst,
        max_wait_ms,
        dimensions: vec![RateLimitDimension::Global],
    }
}

fn circuit_settings(threshold: u32) -> CircuitBreakerSettings {
    CircuitBreakerSettings {
        enabled: true,
        failure_threshold: threshold,
        open_duration_ms: 100,
        half_open_max_calls: 1,
        half_open_success_threshold: 1,
    }
}

#[tokio::test]
async fn governor_rate_limiter_enforces_burst_and_rejects_without_wait_budget() {
    let clock = Arc::new(ManualClock::new(0));
    let limiter = GovernorRateLimiter::new(
        &rate_settings(1, 2, 0),
        clock.clone() as Arc<dyn crate::harness::clock::Clock>,
    )
    .expect("限流器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    assert!(limiter.acquire(&[one_key()], rx.clone()).await.is_ok());
    assert!(limiter.acquire(&[one_key()], rx.clone()).await.is_ok());
    let error = limiter
        .acquire(&[one_key()], rx.clone())
        .await
        .expect_err("突发耗尽必须拒绝");
    assert!(matches!(
        error,
        crate::harness::provider::ProviderError::RateLimited {
            retry_after_ms: Some(_)
        }
    ));

    clock.advance_ms(1_000);
    limiter
        .acquire(&[one_key()], rx)
        .await
        .expect("时钟推进后应补充令牌");
}

#[tokio::test]
async fn governor_rate_limiter_isolates_keys_and_honors_pre_cancelled_token() {
    let clock: Arc<dyn crate::harness::clock::Clock> = Arc::new(ManualClock::new(0));
    let limiter = GovernorRateLimiter::new(&rate_settings(1, 1, 0), clock).expect("限流器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    limiter
        .acquire(&[RateLimitKey::new("model:a")], rx.clone())
        .await
        .expect("key a 首次通过");
    assert!(
        limiter
            .acquire(&[RateLimitKey::new("model:a")], rx.clone())
            .await
            .is_err()
    );
    limiter
        .acquire(&[RateLimitKey::new("model:b")], rx.clone())
        .await
        .expect("不同 key 互不影响");

    let (_cancel_tx, cancelled_rx) = tokio::sync::watch::channel(true);
    let error = limiter
        .acquire(&[RateLimitKey::new("model:c")], cancelled_rx)
        .await
        .expect_err("预取消必须立即失败");
    assert!(matches!(
        error,
        crate::harness::provider::ProviderError::Cancelled
    ));
}

#[tokio::test]
async fn governor_rate_limiter_waits_within_budget_and_wakes() {
    let clock: Arc<dyn crate::harness::clock::Clock> = Arc::new(SystemClock);
    let limiter = GovernorRateLimiter::new(&rate_settings(1_000, 1, 50), clock).expect("限流器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    limiter
        .acquire(&[one_key()], rx.clone())
        .await
        .expect("首次通过");
    tokio::time::timeout(Duration::from_secs(1), limiter.acquire(&[one_key()], rx))
        .await
        .expect("等待路径不应超时")
        .expect("预算内应等待后通过");
}

#[test]
fn circuit_breaker_transitions_closed_open_half_open_closed() {
    let breaker = AtomicCircuitBreaker::new(&circuit_settings(2)).expect("熔断器");
    let key = CircuitKey::for_model(&identity(), "gpt-4o-mini");
    let first = breaker.try_acquire(&key, 0).expect("首次通过");
    breaker.record(first, CircuitOutcome::Failure, 0);
    let second = breaker.try_acquire(&key, 10).expect("第二次通过");
    breaker.record(second, CircuitOutcome::Failure, 10);
    assert_eq!(breaker.snapshot(&key, 10).state, CircuitBreakerState::Open);

    let error = breaker.try_acquire(&key, 60).expect_err("冷却中必须拒绝");
    assert!(matches!(
        error,
        crate::harness::provider::ProviderError::CircuitOpen {
            retry_after_ms: Some(50)
        }
    ));

    let probe = breaker.try_acquire(&key, 110).expect("冷却后允许探测");
    assert!(probe.is_probe());
    assert_eq!(
        breaker.snapshot(&key, 110).state,
        CircuitBreakerState::HalfOpen
    );
    breaker.record(probe, CircuitOutcome::Success, 110);
    assert_eq!(
        breaker.snapshot(&key, 110).state,
        CircuitBreakerState::Closed
    );
    assert!(breaker.try_acquire(&key, 111).is_ok());
}

#[test]
fn circuit_breaker_isolates_keys_and_limits_half_open_probes() {
    let breaker = AtomicCircuitBreaker::new(&circuit_settings(1)).expect("熔断器");
    let key_a = CircuitKey::for_model(&identity(), "model-a");
    let key_b = CircuitKey::for_model(&identity(), "model-b");
    let permit = breaker.try_acquire(&key_a, 0).expect("model-a 通过");
    breaker.record(permit, CircuitOutcome::Failure, 0);
    assert_eq!(breaker.snapshot(&key_a, 0).state, CircuitBreakerState::Open);
    assert!(breaker.try_acquire(&key_b, 0).is_ok());

    let probe = breaker.try_acquire(&key_a, 100).expect("首个探测通过");
    assert!(probe.is_probe());
    let saturated = breaker
        .try_acquire(&key_a, 100)
        .expect_err("半开探测名额耗尽");
    assert!(matches!(
        saturated,
        crate::harness::provider::ProviderError::CircuitOpen {
            retry_after_ms: Some(0)
        }
    ));
    breaker.record(probe, CircuitOutcome::Success, 100);
    assert_eq!(
        breaker.snapshot(&key_a, 100).state,
        CircuitBreakerState::Closed
    );
}

#[test]
fn circuit_breaker_ignores_stale_generation_and_cancelled_probe_reopens() {
    let breaker = AtomicCircuitBreaker::new(&circuit_settings(1)).expect("熔断器");
    let key = CircuitKey::for_model(&identity(), "gpt-4o-mini");
    let stale = breaker.try_acquire(&key, 0).expect("陈旧许可");
    let failing = breaker.try_acquire(&key, 0).expect("失败许可");
    breaker.record(failing, CircuitOutcome::Failure, 0);
    breaker.record(stale, CircuitOutcome::Success, 0);
    assert_eq!(breaker.snapshot(&key, 0).state, CircuitBreakerState::Open);

    let probe = breaker.try_acquire(&key, 100).expect("半开探测");
    breaker.record(probe, CircuitOutcome::Cancelled, 100);
    let snapshot = breaker.snapshot(&key, 100);
    assert_eq!(snapshot.state, CircuitBreakerState::Open);
    assert_eq!(snapshot.retry_after_ms, 100);
}

#[test]
fn settings_reject_invalid_cross_field_values() {
    let settings = ProviderResilienceSettings {
        retry: RetrySettings {
            max_attempts: 1,
            base_delay_ms: 200,
            max_delay_ms: 100,
        },
        ..ProviderResilienceSettings::default()
    };
    assert!(matches!(
        settings.validate(),
        Err(ProviderResilienceSettingsError::RetryDelayOrder { .. })
    ));

    let rate_limit = RateLimitSettings {
        dimensions: vec![RateLimitDimension::Global, RateLimitDimension::Global],
        ..RateLimitSettings::default()
    };
    let settings = ProviderResilienceSettings {
        rate_limit,
        ..ProviderResilienceSettings::default()
    };
    assert!(matches!(
        settings.validate(),
        Err(ProviderResilienceSettingsError::DuplicateRateLimitDimension(_))
    ));

    let settings = ProviderResilienceSettings {
        circuit_breaker: CircuitBreakerSettings {
            half_open_max_calls: 1,
            half_open_success_threshold: 2,
            ..CircuitBreakerSettings::default()
        },
        ..ProviderResilienceSettings::default()
    };
    assert!(matches!(
        settings.validate(),
        Err(ProviderResilienceSettingsError::CircuitHalfOpenSuccessThreshold { .. })
    ));
    assert_eq!(
        RateLimitDimension::parse("credential"),
        Some(RateLimitDimension::Credential)
    );
    assert_eq!(RateLimitDimension::parse("unknown"), None);
}

#[test]
fn catalog_cost_calculator_reports_known_and_unknown_sources() {
    let catalog: Arc<dyn ModelCatalog> = Arc::new(StaticModelCatalog::builtin());
    let calculator = CatalogCostCalculator::new(catalog);
    let estimate = calculator.estimate(
        "gpt-4o-mini",
        TokenUsage {
            input_tokens: 1_000,
            output_tokens: 500,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
    );
    assert_eq!(estimate.input_cost_micros, 150);
    assert_eq!(estimate.output_cost_micros, 300);
    assert_eq!(estimate.total_cost_micros, 450);
    assert_eq!(estimate.source, CostSource::Catalog);
    assert_eq!(estimate.model, "gpt-4o-mini");

    let unknown = calculator.estimate(
        "missing-model",
        TokenUsage {
            input_tokens: 10,
            output_tokens: 10,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
    );
    assert_eq!(unknown.total_cost_micros, 0);
    assert_eq!(unknown.source, CostSource::UnknownModel);
}

#[test]
fn catalog_cost_calculator_prices_cache_reads_and_writes_separately() {
    let calculator = CatalogCostCalculator::new(Arc::new(StaticModelCatalog::builtin()));
    let estimate = calculator.estimate(
        "gpt-4o-mini",
        TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 600_000,
            cache_write_tokens: 100_000,
        },
    );
    // 300k uncached × 0.15 + 600k cache read × 0.075 + 100k cache write × 0。
    assert_eq!(estimate.input_cost_micros, 90_000);
    assert_eq!(estimate.total_cost_micros, 90_000);
}

#[test]
fn catalog_cost_calculator_handles_zero_price_and_saturates_overflow() {
    let zero = ModelDescriptor {
        id: "free".to_owned(),
        aliases: Vec::new(),
        provider: ProviderProtocol::OpenAiChat,
        capabilities: ModelCapabilities::default(),
        input_cost_per_million: 0.0,
        output_cost_per_million: 0.0,
        cache_read_cost_per_million: 0.0,
        cache_write_cost_per_million: 0.0,
    };
    let huge = ModelDescriptor {
        id: "huge".to_owned(),
        aliases: Vec::new(),
        provider: ProviderProtocol::OpenAiChat,
        capabilities: ModelCapabilities::default(),
        input_cost_per_million: f64::MAX,
        output_cost_per_million: f64::MAX,
        cache_read_cost_per_million: f64::MAX,
        cache_write_cost_per_million: f64::MAX,
    };
    let calculator =
        CatalogCostCalculator::new(Arc::new(StaticModelCatalog::with_models(vec![zero, huge])));
    let free = calculator.estimate(
        "free",
        TokenUsage {
            input_tokens: u64::MAX,
            output_tokens: u64::MAX,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
    );
    assert_eq!(free.total_cost_micros, 0);
    let overflow = calculator.estimate(
        "huge",
        TokenUsage {
            input_tokens: u64::MAX,
            output_tokens: u64::MAX,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
    );
    assert_eq!(overflow.input_cost_micros, u64::MAX);
    assert_eq!(overflow.total_cost_micros, u64::MAX);
}

#[tokio::test]
async fn cost_recorder_accumulates_ledger_and_emits_telemetry() {
    let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
    let catalog: Arc<dyn ModelCatalog> = Arc::new(StaticModelCatalog::builtin());
    let ledger: Arc<dyn CostLedger> = Arc::new(InMemoryCostLedger::default());
    let recorder = CostRecorder::new(
        Arc::new(CatalogCostCalculator::new(catalog)),
        Arc::clone(&ledger),
        Arc::clone(&telemetry),
    );
    let request = |id: &str, model: &str, input_tokens, output_tokens| CostRecordRequest {
        id: id.to_owned(),
        project_id: "project".to_owned(),
        session_id: "session".to_owned(),
        run_id: None,
        turn_id: None,
        kind: ModelCallKind::Conversation,
        model: model.to_owned(),
        usage: TokenUsage {
            input_tokens,
            output_tokens,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        latency_ms: 1,
        created_at_ms: 1,
    };
    recorder
        .record(request("call-1", "gpt-4o-mini", 1_000, 500))
        .await
        .expect("记录目录模型账单");
    recorder
        .record(request("call-2", "missing-model", 100, 100))
        .await
        .expect("记录未知模型账单");
    let summary = recorder
        .summary(CostQuery::default())
        .await
        .expect("汇总账单");
    assert_eq!(summary.requests, 2);
    assert_eq!(summary.total_cost_micros, 450);
    assert_eq!(summary.catalog_priced_requests, 1);
    assert_eq!(summary.unknown_pricing_requests, 1);
    assert_eq!(summary.by_model["gpt-4o-mini"].requests, 1);
    assert_eq!(summary.by_model["missing-model"].total_cost_micros, 0);
}
