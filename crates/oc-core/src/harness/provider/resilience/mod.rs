//! Provider 弹性与成本治理组件。
//!
//! 目录装配：
//! - `keys`：Provider 身份、限流维度与熔断 key；
//! - `settings`：重试/限流/熔断配置模型与校验；
//! - `rate_limit`：`RateLimiter` 端口、`governor` GCRA 实现与装饰器；
//! - `circuit`：`CircuitBreaker` 端口、`atomic-circuit-breaker` 实现与装饰器；
//! - `cost`：`CostCalculator`、`CostLedger`、持久化适配与 `CostRecorder`；
//! - `assembly`：按配置装配弹性 Provider 与默认成本记账器。

mod assembly;
mod circuit;
mod cost;
mod error;
mod keys;
mod rate_limit;
pub(crate) mod settings;

pub use assembly::{build_persistent_cost_recorder, build_resilient_provider};
pub use circuit::{
    AtomicCircuitBreaker, CircuitBreaker, CircuitBreakerState, CircuitBreakingProvider,
    CircuitOutcome, CircuitPermit, CircuitSnapshot, NoopCircuitBreaker,
};
pub use cost::{
    CatalogCostCalculator, CostCalculator, CostError, CostEstimate, CostFuture, CostLedger,
    CostRecordRequest, CostRecorder, CostSource, CostSummary, InMemoryCostLedger, ModelCostSummary,
    RepositoryCostLedger, aggregate_records,
};
pub use error::ProviderResilienceSettingsError;
pub use keys::{CircuitKey, ProviderIdentity, RateLimitDimension, RateLimitKey, rate_limit_keys};
pub use rate_limit::{
    GovernorRateLimiter, NoopRateLimiter, RateLimitedProvider, RateLimiter, build_rate_limiter,
};
pub use settings::{
    CircuitBreakerSettings, ProviderResilienceSettings, RateLimitSettings, RetrySettings,
};
