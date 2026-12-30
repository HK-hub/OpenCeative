//! 运行时租约配置：TTL 与续约间隔。

use serde::{Deserialize, Serialize};

/// 默认租约 TTL（毫秒）。
pub const DEFAULT_LEASE_TTL_MS: u64 = 30_000;
/// 默认续约间隔（毫秒）。
pub const DEFAULT_LEASE_RENEW_INTERVAL_MS: u64 = 10_000;
/// TTL 下界（毫秒）。
pub const MIN_LEASE_TTL_MS: u64 = 1_000;
/// TTL 上界（毫秒）。
pub const MAX_LEASE_TTL_MS: u64 = 600_000;
/// 续约间隔下界（毫秒）。
pub const MIN_LEASE_RENEW_INTERVAL_MS: u64 = 200;
/// 续约间隔上界（毫秒）。
pub const MAX_LEASE_RENEW_INTERVAL_MS: u64 = 300_000;

/// 多进程 worker 租约设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseSettings {
    /// 租约存活时间（毫秒）。
    pub ttl_ms: u64,
    /// 续约间隔（毫秒），必须小于 TTL。
    pub renew_interval_ms: u64,
}

impl Default for LeaseSettings {
    fn default() -> Self {
        Self {
            ttl_ms: DEFAULT_LEASE_TTL_MS,
            renew_interval_ms: DEFAULT_LEASE_RENEW_INTERVAL_MS,
        }
    }
}

impl LeaseSettings {
    /// 校验范围与续约间隔小于 TTL。
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_LEASE_TTL_MS..=MAX_LEASE_TTL_MS).contains(&self.ttl_ms) {
            return Err(format!(
                "runtime.lease_ttl_ms 必须在 {MIN_LEASE_TTL_MS}..={MAX_LEASE_TTL_MS} 之间"
            ));
        }
        if !(MIN_LEASE_RENEW_INTERVAL_MS..=MAX_LEASE_RENEW_INTERVAL_MS)
            .contains(&self.renew_interval_ms)
        {
            return Err(format!(
                "runtime.lease_renew_interval_ms 必须在 {MIN_LEASE_RENEW_INTERVAL_MS}..={MAX_LEASE_RENEW_INTERVAL_MS} 之间"
            ));
        }
        if self.renew_interval_ms >= self.ttl_ms {
            return Err("runtime.lease_renew_interval_ms 必须小于 runtime.lease_ttl_ms".to_owned());
        }
        Ok(())
    }
}
