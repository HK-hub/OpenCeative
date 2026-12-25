//! 从配置中心解析 Provider 重试、限流与熔断参数。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_PROVIDER_CIRCUIT_BREAKER_ENABLED,
    KEY_PROVIDER_CIRCUIT_BREAKER_FAILURE_THRESHOLD,
    KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_MAX_CALLS,
    KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_SUCCESS_THRESHOLD,
    KEY_PROVIDER_CIRCUIT_BREAKER_OPEN_DURATION_MS, KEY_PROVIDER_RATE_LIMIT_BURST_SIZE,
    KEY_PROVIDER_RATE_LIMIT_DIMENSIONS, KEY_PROVIDER_RATE_LIMIT_ENABLED,
    KEY_PROVIDER_RATE_LIMIT_MAX_REQUESTS_PER_SECOND, KEY_PROVIDER_RATE_LIMIT_MAX_WAIT_MS,
    KEY_PROVIDER_RETRY_BASE_DELAY_MS, KEY_PROVIDER_RETRY_MAX_ATTEMPTS,
    KEY_PROVIDER_RETRY_MAX_DELAY_MS,
};
use crate::harness::provider::{
    CircuitBreakerSettings, ProviderResilienceSettings, RateLimitDimension, RateLimitSettings,
    RetrySettings,
};

use super::readers::{bool_value, invalid_value, string_list_value, u64_value};
use super::types::RuntimeConfigError;

pub(super) async fn resolve_provider_resilience(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<ProviderResilienceSettings, RuntimeConfigError> {
    let retry = resolve_retry(resolver, scope).await?;
    let rate_limit = resolve_rate_limit(resolver, scope).await?;
    let circuit_breaker = resolve_circuit_breaker(resolver, scope).await?;
    let settings = ProviderResilienceSettings {
        retry,
        rate_limit,
        circuit_breaker,
    };
    settings.validate()?;
    Ok(settings)
}

async fn resolve_retry(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<RetrySettings, RuntimeConfigError> {
    let max_attempts_raw = u64_value(resolver, KEY_PROVIDER_RETRY_MAX_ATTEMPTS, scope).await?;
    Ok(RetrySettings {
        max_attempts: u32::try_from(max_attempts_raw)
            .map_err(|_| invalid_value(KEY_PROVIDER_RETRY_MAX_ATTEMPTS, "超出 u32 可表示范围"))?,
        base_delay_ms: u64_value(resolver, KEY_PROVIDER_RETRY_BASE_DELAY_MS, scope).await?,
        max_delay_ms: u64_value(resolver, KEY_PROVIDER_RETRY_MAX_DELAY_MS, scope).await?,
    })
}

async fn resolve_rate_limit(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<RateLimitSettings, RuntimeConfigError> {
    let rate_raw = u64_value(
        resolver,
        KEY_PROVIDER_RATE_LIMIT_MAX_REQUESTS_PER_SECOND,
        scope,
    )
    .await?;
    let burst_raw = u64_value(resolver, KEY_PROVIDER_RATE_LIMIT_BURST_SIZE, scope).await?;
    let raw_dimensions =
        string_list_value(resolver, KEY_PROVIDER_RATE_LIMIT_DIMENSIONS, scope).await?;
    let dimensions = raw_dimensions
        .into_iter()
        .map(|value| {
            RateLimitDimension::parse(&value).ok_or_else(|| {
                invalid_value(
                    KEY_PROVIDER_RATE_LIMIT_DIMENSIONS,
                    format!("不支持的限流维度：{value}"),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(RateLimitSettings {
        enabled: bool_value(resolver, KEY_PROVIDER_RATE_LIMIT_ENABLED, scope).await?,
        max_requests_per_second: u32::try_from(rate_raw).map_err(|_| {
            invalid_value(
                KEY_PROVIDER_RATE_LIMIT_MAX_REQUESTS_PER_SECOND,
                "超出 u32 可表示范围",
            )
        })?,
        burst_size: u32::try_from(burst_raw).map_err(|_| {
            invalid_value(KEY_PROVIDER_RATE_LIMIT_BURST_SIZE, "超出 u32 可表示范围")
        })?,
        max_wait_ms: u64_value(resolver, KEY_PROVIDER_RATE_LIMIT_MAX_WAIT_MS, scope).await?,
        dimensions,
    })
}

async fn resolve_circuit_breaker(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<CircuitBreakerSettings, RuntimeConfigError> {
    let failure_raw = u64_value(
        resolver,
        KEY_PROVIDER_CIRCUIT_BREAKER_FAILURE_THRESHOLD,
        scope,
    )
    .await?;
    let max_calls_raw = u64_value(
        resolver,
        KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_MAX_CALLS,
        scope,
    )
    .await?;
    let success_raw = u64_value(
        resolver,
        KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_SUCCESS_THRESHOLD,
        scope,
    )
    .await?;
    Ok(CircuitBreakerSettings {
        enabled: bool_value(resolver, KEY_PROVIDER_CIRCUIT_BREAKER_ENABLED, scope).await?,
        failure_threshold: u32::try_from(failure_raw).map_err(|_| {
            invalid_value(
                KEY_PROVIDER_CIRCUIT_BREAKER_FAILURE_THRESHOLD,
                "超出 u32 可表示范围",
            )
        })?,
        open_duration_ms: u64_value(
            resolver,
            KEY_PROVIDER_CIRCUIT_BREAKER_OPEN_DURATION_MS,
            scope,
        )
        .await?,
        half_open_max_calls: u16::try_from(max_calls_raw).map_err(|_| {
            invalid_value(
                KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_MAX_CALLS,
                "超出 u16 可表示范围",
            )
        })?,
        half_open_success_threshold: u16::try_from(success_raw).map_err(|_| {
            invalid_value(
                KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_SUCCESS_THRESHOLD,
                "超出 u16 可表示范围",
            )
        })?,
    })
}
