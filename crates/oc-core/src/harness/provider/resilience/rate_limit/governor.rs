//! 基于 `governor` GCRA 算法的 keyed 限流实现。

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use governor::clock::Clock as GovernorClock;
use governor::middleware::NoOpMiddleware;
use governor::state::keyed::DefaultKeyedStateStore;
use governor::{Quota, RateLimiter as GovernorCore};

use crate::harness::clock::Clock;
use crate::harness::execution::CancelToken;
use crate::harness::provider::{ProviderError, ProviderFuture};

use super::super::keys::RateLimitKey;
use super::super::settings::{
    MAX_RATE_LIMIT_BURST_SIZE, MAX_RATE_LIMIT_REQUESTS_PER_SECOND, ProviderResilienceSettingsError,
    RateLimitSettings,
};
use super::port::RateLimiter;

type KeyedLimiter = GovernorCore<
    RateLimitKey,
    DefaultKeyedStateStore<RateLimitKey>,
    PortClock,
    NoOpMiddleware<Duration>,
>;

/// 把项目 `Clock` 映射为 `governor` 可接受的时间源。
#[derive(Clone)]
struct PortClock {
    clock: Arc<dyn Clock>,
}

impl GovernorClock for PortClock {
    type Instant = Duration;

    fn now(&self) -> Self::Instant {
        Duration::from_millis(self.clock.now_ms())
    }
}

/// 基于 GCRA 的 keyed 限流器。
pub struct GovernorRateLimiter {
    limiter: KeyedLimiter,
    clock: Arc<dyn Clock>,
    max_wait_ms: u64,
}

impl GovernorRateLimiter {
    /// 使用限流配置与时钟构造限流器。
    pub fn new(
        settings: &RateLimitSettings,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, ProviderResilienceSettingsError> {
        settings.validate()?;
        let quota = build_quota(settings)?;
        let port_clock = PortClock {
            clock: Arc::clone(&clock),
        };
        let limiter: KeyedLimiter =
            GovernorCore::new(quota, DefaultKeyedStateStore::default(), port_clock);
        Ok(Self {
            limiter,
            clock,
            max_wait_ms: settings.max_wait_ms,
        })
    }

    fn wait_for_keys(&self, keys: &[RateLimitKey]) -> u64 {
        let now = Duration::from_millis(self.clock.now_ms());
        for key in keys {
            if let Err(not_until) = self.limiter.check_key(key) {
                return ceil_duration_ms(not_until.wait_time_from(now));
            }
        }
        0
    }
}

impl RateLimiter for GovernorRateLimiter {
    fn acquire(
        &self,
        keys: &[RateLimitKey],
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<(), ProviderError>> {
        let keys = keys.to_vec();
        Box::pin(async move {
            if keys.is_empty() {
                return Ok(());
            }
            let mut remaining_wait_ms = self.max_wait_ms;
            loop {
                if *cancel.borrow() {
                    return Err(ProviderError::Cancelled);
                }
                let wait_ms = self.wait_for_keys(&keys);
                if wait_ms == 0 {
                    return Ok(());
                }
                if wait_ms > remaining_wait_ms {
                    return Err(ProviderError::RateLimited {
                        retry_after_ms: Some(wait_ms),
                    });
                }
                let mut wait_cancel = cancel.clone();
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => {
                        remaining_wait_ms = remaining_wait_ms.saturating_sub(wait_ms);
                    }
                    _ = wait_cancel.changed() => return Err(ProviderError::Cancelled),
                }
            }
        })
    }
}

fn build_quota(settings: &RateLimitSettings) -> Result<Quota, ProviderResilienceSettingsError> {
    let rate = NonZeroU32::new(settings.max_requests_per_second).ok_or(
        ProviderResilienceSettingsError::RateLimitRate {
            value: settings.max_requests_per_second,
            max: MAX_RATE_LIMIT_REQUESTS_PER_SECOND,
        },
    )?;
    let burst = NonZeroU32::new(settings.burst_size).ok_or(
        ProviderResilienceSettingsError::RateLimitBurst {
            value: settings.burst_size,
            max: MAX_RATE_LIMIT_BURST_SIZE,
        },
    )?;
    Ok(Quota::per_second(rate).allow_burst(burst))
}

fn ceil_duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}
