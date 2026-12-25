//! Provider 弹性配置校验错误。

/// Provider 弹性配置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderResilienceSettingsError {
    /// 最大重试次数越界。
    #[error("provider.retry.max_attempts={value} 超出允许范围 0..={max}")]
    RetryMaxAttempts {
        /// 实际配置值。
        value: u32,
        /// 允许上限。
        max: u32,
    },
    /// 重试延迟越界。
    #[error("provider.retry.{field}={value} 超出上限 {max}")]
    RetryDelayLimit {
        /// 字段名。
        field: &'static str,
        /// 实际配置值。
        value: u64,
        /// 允许上限。
        max: u64,
    },
    /// 基础延迟大于最大延迟。
    #[error("provider.retry.base_delay_ms={base_delay_ms} 不能大于 max_delay_ms={max_delay_ms}")]
    RetryDelayOrder {
        /// 基础延迟。
        base_delay_ms: u64,
        /// 最大延迟。
        max_delay_ms: u64,
    },
    /// 限流速率越界。
    #[error("provider.rate_limit.max_requests_per_second={value} 超出允许范围 1..={max}")]
    RateLimitRate {
        /// 实际配置值。
        value: u32,
        /// 允许上限。
        max: u32,
    },
    /// 突发容量越界。
    #[error("provider.rate_limit.burst_size={value} 超出允许范围 1..={max}")]
    RateLimitBurst {
        /// 实际配置值。
        value: u32,
        /// 允许上限。
        max: u32,
    },
    /// 限流等待上限越界。
    #[error("provider.rate_limit.max_wait_ms={value} 超出上限 {max}")]
    RateLimitMaxWait {
        /// 实际配置值。
        value: u64,
        /// 允许上限。
        max: u64,
    },
    /// 启用限流但未选择维度。
    #[error("provider.rate_limit.dimensions 在限流启用时不能为空")]
    EmptyRateLimitDimensions,
    /// 限流维度重复。
    #[error("provider.rate_limit.dimensions 含重复维度：{0}")]
    DuplicateRateLimitDimension(String),
    /// 连续失败阈值越界。
    #[error("provider.circuit_breaker.failure_threshold={value} 超出允许范围 1..={max}")]
    CircuitFailureThreshold {
        /// 实际配置值。
        value: u32,
        /// 允许上限。
        max: u32,
    },
    /// 熔断冷却时长越界。
    #[error("provider.circuit_breaker.open_duration_ms={value} 超出允许范围 1..={max}")]
    CircuitOpenDuration {
        /// 实际配置值。
        value: u64,
        /// 允许上限。
        max: u64,
    },
    /// 半开最大探测数越界。
    #[error("provider.circuit_breaker.half_open_max_calls={value} 超出允许范围 1..={max}")]
    CircuitHalfOpenCalls {
        /// 实际配置值。
        value: u16,
        /// 允许上限。
        max: u16,
    },
    /// 半开成功阈值越界。
    #[error(
        "provider.circuit_breaker.half_open_success_threshold={threshold} 超出允许范围 1..={max}"
    )]
    CircuitHalfOpenSuccessThreshold {
        /// 实际配置值。
        threshold: u16,
        /// 允许上限（等于半开最大探测数）。
        max: u16,
    },
    /// 熔断核心配置构造失败。
    #[error("熔断器配置无效：{0}")]
    InvalidCircuitConfiguration(String),
}
