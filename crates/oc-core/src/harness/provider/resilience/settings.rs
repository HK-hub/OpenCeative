//! Provider 弹性设置：重试、限流、熔断的可配置参数与校验。
//!
//! 默认值只在 [`ProviderResilienceSettings::default`] 与配置种子中出现；
//! 运行时必须从配置中心解析后显式传入，禁止在组合根硬编码。

use serde::{Deserialize, Serialize};

pub use super::error::ProviderResilienceSettingsError;
use super::keys::RateLimitDimension;

/// 默认最大重试次数（不含首次请求）。
pub const DEFAULT_RETRY_MAX_ATTEMPTS: u32 = 4;
/// 默认指数退避基础延迟（毫秒）。
pub const DEFAULT_RETRY_BASE_DELAY_MS: u64 = 500;
/// 默认单次退避最大延迟（毫秒）。
pub const DEFAULT_RETRY_MAX_DELAY_MS: u64 = 8_000;
/// 允许的最大重试次数上限。
pub const MAX_RETRY_ATTEMPTS_LIMIT: u32 = 10;
/// 允许的单次退避最大延迟上限（毫秒）。
pub const MAX_RETRY_DELAY_MS_LIMIT: u64 = 300_000;
/// 默认启用本地 Provider 限流。
pub const DEFAULT_RATE_LIMIT_ENABLED: bool = true;
/// 默认每维度每秒令牌数。
pub const DEFAULT_RATE_LIMIT_MAX_REQUESTS_PER_SECOND: u32 = 10;
/// 默认每维度突发容量。
pub const DEFAULT_RATE_LIMIT_BURST_SIZE: u32 = 20;
/// 默认限流准入最长等待毫秒数。
pub const DEFAULT_RATE_LIMIT_MAX_WAIT_MS: u64 = 10_000;
/// 默认启用的限流维度。
pub const DEFAULT_RATE_LIMIT_DIMENSIONS: [RateLimitDimension; 4] = [
    RateLimitDimension::Global,
    RateLimitDimension::Provider,
    RateLimitDimension::Model,
    RateLimitDimension::Credential,
];
/// 允许的每秒请求数上限。
pub const MAX_RATE_LIMIT_REQUESTS_PER_SECOND: u32 = 10_000;
/// 允许的突发容量上限。
pub const MAX_RATE_LIMIT_BURST_SIZE: u32 = 10_000;
/// 允许的限流等待上限（毫秒）。
pub const MAX_RATE_LIMIT_WAIT_MS: u64 = 300_000;
/// 默认启用 Provider 熔断。
pub const DEFAULT_CIRCUIT_BREAKER_ENABLED: bool = true;
/// 默认连续失败阈值。
pub const DEFAULT_CIRCUIT_FAILURE_THRESHOLD: u32 = 3;
/// 默认熔断冷却时长（毫秒）。
pub const DEFAULT_CIRCUIT_OPEN_DURATION_MS: u64 = 30_000;
/// 默认半开最大并发探测数。
pub const DEFAULT_CIRCUIT_HALF_OPEN_MAX_CALLS: u16 = 1;
/// 默认半开恢复所需连续成功数。
pub const DEFAULT_CIRCUIT_HALF_OPEN_SUCCESS_THRESHOLD: u16 = 1;
/// 允许的连续失败阈值上限。
pub const MAX_CIRCUIT_FAILURE_THRESHOLD: u32 = 1_000;
/// 允许的熔断冷却时长上限（毫秒）。
pub const MAX_CIRCUIT_OPEN_DURATION_MS: u64 = 3_600_000;
/// 允许的半开最大探测数上限。
pub const MAX_CIRCUIT_HALF_OPEN_CALLS: u16 = 64;

/// Provider 重试设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetrySettings {
    /// 初始请求失败后的最大重试次数。
    pub max_attempts: u32,
    /// 指数退避基础延迟（毫秒）。
    pub base_delay_ms: u64,
    /// 单次退避与 Retry-After 最大延迟（毫秒）。
    pub max_delay_ms: u64,
}

impl Default for RetrySettings {
    fn default() -> Self {
        Self {
            max_attempts: DEFAULT_RETRY_MAX_ATTEMPTS,
            base_delay_ms: DEFAULT_RETRY_BASE_DELAY_MS,
            max_delay_ms: DEFAULT_RETRY_MAX_DELAY_MS,
        }
    }
}

impl RetrySettings {
    /// 校验重试参数范围与延迟顺序。
    pub fn validate(&self) -> Result<(), ProviderResilienceSettingsError> {
        if self.max_attempts > MAX_RETRY_ATTEMPTS_LIMIT {
            return Err(ProviderResilienceSettingsError::RetryMaxAttempts {
                value: self.max_attempts,
                max: MAX_RETRY_ATTEMPTS_LIMIT,
            });
        }
        if self.base_delay_ms > MAX_RETRY_DELAY_MS_LIMIT {
            return Err(ProviderResilienceSettingsError::RetryDelayLimit {
                field: "base_delay_ms",
                value: self.base_delay_ms,
                max: MAX_RETRY_DELAY_MS_LIMIT,
            });
        }
        if self.max_delay_ms > MAX_RETRY_DELAY_MS_LIMIT {
            return Err(ProviderResilienceSettingsError::RetryDelayLimit {
                field: "max_delay_ms",
                value: self.max_delay_ms,
                max: MAX_RETRY_DELAY_MS_LIMIT,
            });
        }
        if self.base_delay_ms > self.max_delay_ms {
            return Err(ProviderResilienceSettingsError::RetryDelayOrder {
                base_delay_ms: self.base_delay_ms,
                max_delay_ms: self.max_delay_ms,
            });
        }
        Ok(())
    }
}

/// Provider 限流设置；令牌桶按启用维度分别维护状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitSettings {
    /// 是否启用本地限流。
    pub enabled: bool,
    /// 每个维度每秒补充的请求令牌数。
    pub max_requests_per_second: u32,
    /// 每个维度的突发容量。
    pub burst_size: u32,
    /// 准入最长等待毫秒数；0 表示不等待。
    pub max_wait_ms: u64,
    /// 启用的限流维度。
    pub dimensions: Vec<RateLimitDimension>,
}

impl Default for RateLimitSettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_RATE_LIMIT_ENABLED,
            max_requests_per_second: DEFAULT_RATE_LIMIT_MAX_REQUESTS_PER_SECOND,
            burst_size: DEFAULT_RATE_LIMIT_BURST_SIZE,
            max_wait_ms: DEFAULT_RATE_LIMIT_MAX_WAIT_MS,
            dimensions: DEFAULT_RATE_LIMIT_DIMENSIONS.to_vec(),
        }
    }
}

impl RateLimitSettings {
    /// 校验令牌桶参数、等待上限与维度配置。
    pub fn validate(&self) -> Result<(), ProviderResilienceSettingsError> {
        if self.max_requests_per_second == 0
            || self.max_requests_per_second > MAX_RATE_LIMIT_REQUESTS_PER_SECOND
        {
            return Err(ProviderResilienceSettingsError::RateLimitRate {
                value: self.max_requests_per_second,
                max: MAX_RATE_LIMIT_REQUESTS_PER_SECOND,
            });
        }
        if self.burst_size == 0 || self.burst_size > MAX_RATE_LIMIT_BURST_SIZE {
            return Err(ProviderResilienceSettingsError::RateLimitBurst {
                value: self.burst_size,
                max: MAX_RATE_LIMIT_BURST_SIZE,
            });
        }
        if self.max_wait_ms > MAX_RATE_LIMIT_WAIT_MS {
            return Err(ProviderResilienceSettingsError::RateLimitMaxWait {
                value: self.max_wait_ms,
                max: MAX_RATE_LIMIT_WAIT_MS,
            });
        }
        if !self.enabled {
            return Ok(());
        }
        if self.dimensions.is_empty() {
            return Err(ProviderResilienceSettingsError::EmptyRateLimitDimensions);
        }
        for (index, dimension) in self.dimensions.iter().enumerate() {
            if self.dimensions[..index].contains(dimension) {
                return Err(
                    ProviderResilienceSettingsError::DuplicateRateLimitDimension(
                        dimension.as_str().to_owned(),
                    ),
                );
            }
        }
        Ok(())
    }
}

/// Provider 熔断设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CircuitBreakerSettings {
    /// 是否启用熔断。
    pub enabled: bool,
    /// 连续可重试失败阈值。
    pub failure_threshold: u32,
    /// 打开状态冷却时长（毫秒）。
    pub open_duration_ms: u64,
    /// 半开状态最大并发探测数。
    pub half_open_max_calls: u16,
    /// 半开恢复所需连续成功探测数。
    pub half_open_success_threshold: u16,
}

impl Default for CircuitBreakerSettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_CIRCUIT_BREAKER_ENABLED,
            failure_threshold: DEFAULT_CIRCUIT_FAILURE_THRESHOLD,
            open_duration_ms: DEFAULT_CIRCUIT_OPEN_DURATION_MS,
            half_open_max_calls: DEFAULT_CIRCUIT_HALF_OPEN_MAX_CALLS,
            half_open_success_threshold: DEFAULT_CIRCUIT_HALF_OPEN_SUCCESS_THRESHOLD,
        }
    }
}

impl CircuitBreakerSettings {
    /// 校验失败阈值、冷却时长与半开探测配置。
    pub fn validate(&self) -> Result<(), ProviderResilienceSettingsError> {
        if self.failure_threshold == 0 || self.failure_threshold > MAX_CIRCUIT_FAILURE_THRESHOLD {
            return Err(ProviderResilienceSettingsError::CircuitFailureThreshold {
                value: self.failure_threshold,
                max: MAX_CIRCUIT_FAILURE_THRESHOLD,
            });
        }
        if self.open_duration_ms == 0 || self.open_duration_ms > MAX_CIRCUIT_OPEN_DURATION_MS {
            return Err(ProviderResilienceSettingsError::CircuitOpenDuration {
                value: self.open_duration_ms,
                max: MAX_CIRCUIT_OPEN_DURATION_MS,
            });
        }
        if self.half_open_max_calls == 0 || self.half_open_max_calls > MAX_CIRCUIT_HALF_OPEN_CALLS {
            return Err(ProviderResilienceSettingsError::CircuitHalfOpenCalls {
                value: self.half_open_max_calls,
                max: MAX_CIRCUIT_HALF_OPEN_CALLS,
            });
        }
        if self.half_open_success_threshold == 0
            || self.half_open_success_threshold > self.half_open_max_calls
        {
            return Err(
                ProviderResilienceSettingsError::CircuitHalfOpenSuccessThreshold {
                    threshold: self.half_open_success_threshold,
                    max: self.half_open_max_calls,
                },
            );
        }
        Ok(())
    }
}

/// Provider 弹性设置聚合。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProviderResilienceSettings {
    /// 重试策略参数。
    pub retry: RetrySettings,
    /// 限流策略参数。
    pub rate_limit: RateLimitSettings,
    /// 熔断策略参数。
    pub circuit_breaker: CircuitBreakerSettings,
}

impl ProviderResilienceSettings {
    /// 校验全部 Provider 弹性配置。
    pub fn validate(&self) -> Result<(), ProviderResilienceSettingsError> {
        self.retry.validate()?;
        self.rate_limit.validate()?;
        self.circuit_breaker.validate()
    }
}
