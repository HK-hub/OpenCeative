//! Provider 弹性组合：按限流 → 熔断 → 重试顺序装配装饰器。

use std::sync::Arc;

use crate::domain::repositories::ModelCallRepository;
use crate::harness::clock::Clock;
use crate::harness::provider::{
    ChatProvider, ExponentialBackoffRetry, RetryPolicy, RetryingProvider,
};
use crate::harness::telemetry::TelemetrySink;

use super::circuit::{AtomicCircuitBreaker, CircuitBreaker, CircuitBreakingProvider};
use super::cost::{
    CatalogCostCalculator, CostCalculator, CostLedger, CostRecorder, RepositoryCostLedger,
};
use super::keys::ProviderIdentity;
use super::rate_limit::{RateLimitedProvider, build_rate_limiter};
use super::settings::{ProviderResilienceSettings, ProviderResilienceSettingsError};
use crate::harness::provider::{ModelCatalog, StaticModelCatalog};

/// 按配置装配 Provider 弹性装饰器。
///
/// 组合顺序（由外到内）：限流 → 熔断 → 重试 → 实际协议适配器。
/// 一次逻辑调用只申请一次限流许可并只计一次熔断结果；重试尝试在熔断
/// 许可内进行，避免重试放大熔断失败计数。配置非法时在启动阶段显式失败。
pub fn build_resilient_provider(
    inner: Arc<dyn ChatProvider>,
    identity: ProviderIdentity,
    settings: &ProviderResilienceSettings,
    clock: Arc<dyn Clock>,
) -> Result<Arc<dyn ChatProvider>, ProviderResilienceSettingsError> {
    settings.validate()?;
    let retry: Arc<dyn RetryPolicy> =
        Arc::new(ExponentialBackoffRetry::from_settings(&settings.retry));
    let provider: Arc<dyn ChatProvider> =
        Arc::new(RetryingProvider::new(inner, retry, Arc::clone(&clock)));
    let provider: Arc<dyn ChatProvider> = if settings.circuit_breaker.enabled {
        let breaker: Arc<dyn CircuitBreaker> =
            Arc::new(AtomicCircuitBreaker::new(&settings.circuit_breaker)?);
        Arc::new(CircuitBreakingProvider::new(
            provider,
            breaker,
            Arc::clone(&clock),
            identity.clone(),
        ))
    } else {
        provider
    };
    let provider: Arc<dyn ChatProvider> = if settings.rate_limit.enabled {
        let limiter = build_rate_limiter(&settings.rate_limit, Arc::clone(&clock))?;
        Arc::new(RateLimitedProvider::new(
            provider,
            limiter,
            settings.rate_limit.dimensions.clone(),
            identity,
        ))
    } else {
        provider
    };
    Ok(provider)
}

/// 使用内置模型目录、持久化账单仓储与给定遥测构造成本记账器。
pub fn build_persistent_cost_recorder(
    telemetry: Arc<dyn TelemetrySink>,
    repository: Arc<dyn ModelCallRepository>,
) -> Arc<CostRecorder> {
    let catalog: Arc<dyn ModelCatalog> = Arc::new(StaticModelCatalog::builtin());
    let calculator: Arc<dyn CostCalculator> = Arc::new(CatalogCostCalculator::new(catalog));
    let ledger: Arc<dyn CostLedger> = Arc::new(RepositoryCostLedger::new(repository));
    Arc::new(CostRecorder::new(calculator, ledger, telemetry))
}
