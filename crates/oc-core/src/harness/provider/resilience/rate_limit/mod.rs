//! Provider 限流端口与实现装配。
//!
//! 端口只暴露 key 列表准入；默认实现使用 `governor` 的 GCRA 令牌桶，
//! 测试可注入 `NoopRateLimiter` 或自定义替身。

mod governor;
mod port;
mod provider;

use std::sync::Arc;

use crate::harness::clock::Clock;

pub use governor::GovernorRateLimiter;
pub use port::{NoopRateLimiter, RateLimiter};
pub use provider::RateLimitedProvider;

use super::settings::{ProviderResilienceSettingsError, RateLimitSettings};

/// 按限流设置构造默认限流器；禁用时返回无操作实现。
pub fn build_rate_limiter(
    settings: &RateLimitSettings,
    clock: Arc<dyn Clock>,
) -> Result<Arc<dyn RateLimiter>, ProviderResilienceSettingsError> {
    settings.validate()?;
    if !settings.enabled {
        return Ok(Arc::new(NoopRateLimiter));
    }
    let limiter = GovernorRateLimiter::new(settings, clock)?;
    Ok(Arc::new(limiter))
}
