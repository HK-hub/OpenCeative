//! Outbox 投递设置：轮询、批量、重试次数与指数退避范围。

use serde::{Deserialize, Serialize};

/// 默认轮询间隔（毫秒）。
pub const DEFAULT_OUTBOX_POLL_INTERVAL_MS: u64 = 1_000;
/// 轮询间隔下限（毫秒）。
pub const MIN_OUTBOX_POLL_INTERVAL_MS: u64 = 100;
/// 轮询间隔上限（毫秒）。
pub const MAX_OUTBOX_POLL_INTERVAL_MS: u64 = 60_000;
/// 默认单批事件数量。
pub const DEFAULT_OUTBOX_BATCH_SIZE: usize = 32;
/// 单批事件数量上限。
pub const MAX_OUTBOX_BATCH_SIZE: usize = 500;
/// 默认最大投递尝试次数。
pub const DEFAULT_OUTBOX_MAX_ATTEMPTS: usize = 5;
/// 最大投递尝试次数上限。
pub const MAX_OUTBOX_MAX_ATTEMPTS: usize = 20;
/// 默认重试基础退避（毫秒）。
pub const DEFAULT_OUTBOX_RETRY_BASE_DELAY_MS: u64 = 500;
/// 重试基础退避下限（毫秒）。
pub const MIN_OUTBOX_RETRY_BASE_DELAY_MS: u64 = 50;
/// 重试基础退避上限（毫秒）。
pub const MAX_OUTBOX_RETRY_BASE_DELAY_MS: u64 = 60_000;
/// 默认重试最大退避（毫秒）。
pub const DEFAULT_OUTBOX_RETRY_MAX_DELAY_MS: u64 = 30_000;
/// 重试最大退避下限（毫秒）。
pub const MIN_OUTBOX_RETRY_MAX_DELAY_MS: u64 = 1_000;
/// 重试最大退避上限（毫秒）。
pub const MAX_OUTBOX_RETRY_MAX_DELAY_MS: u64 = 600_000;

/// Outbox 投递设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxSettings {
    /// 是否启用 Outbox 后台 worker。
    pub enabled: bool,
    /// worker 轮询间隔（毫秒）。
    pub poll_interval_ms: u64,
    /// 单次批处理事件数量上限。
    pub batch_size: usize,
    /// 单事件最大投递尝试次数，达到后进入死信。
    pub max_attempts: usize,
    /// 指数退避基础延迟（毫秒）。
    pub retry_base_delay_ms: u64,
    /// 指数退避最大延迟（毫秒）。
    pub retry_max_delay_ms: u64,
}

impl Default for OutboxSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            poll_interval_ms: DEFAULT_OUTBOX_POLL_INTERVAL_MS,
            batch_size: DEFAULT_OUTBOX_BATCH_SIZE,
            max_attempts: DEFAULT_OUTBOX_MAX_ATTEMPTS,
            retry_base_delay_ms: DEFAULT_OUTBOX_RETRY_BASE_DELAY_MS,
            retry_max_delay_ms: DEFAULT_OUTBOX_RETRY_MAX_DELAY_MS,
        }
    }
}

impl OutboxSettings {
    /// 校验范围与跨字段约束（基础退避不得大于最大退避）。
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_OUTBOX_POLL_INTERVAL_MS..=MAX_OUTBOX_POLL_INTERVAL_MS)
            .contains(&self.poll_interval_ms)
        {
            return Err(format!(
                "outbox.poll_interval_ms 必须在 {MIN_OUTBOX_POLL_INTERVAL_MS}..={MAX_OUTBOX_POLL_INTERVAL_MS} 之间"
            ));
        }
        if self.batch_size == 0 || self.batch_size > MAX_OUTBOX_BATCH_SIZE {
            return Err(format!(
                "outbox.batch_size 必须在 1..={MAX_OUTBOX_BATCH_SIZE} 之间"
            ));
        }
        if self.max_attempts == 0 || self.max_attempts > MAX_OUTBOX_MAX_ATTEMPTS {
            return Err(format!(
                "outbox.max_attempts 必须在 1..={MAX_OUTBOX_MAX_ATTEMPTS} 之间"
            ));
        }
        if !(MIN_OUTBOX_RETRY_BASE_DELAY_MS..=MAX_OUTBOX_RETRY_BASE_DELAY_MS)
            .contains(&self.retry_base_delay_ms)
        {
            return Err(format!(
                "outbox.retry_base_delay_ms 必须在 {MIN_OUTBOX_RETRY_BASE_DELAY_MS}..={MAX_OUTBOX_RETRY_BASE_DELAY_MS} 之间"
            ));
        }
        if !(MIN_OUTBOX_RETRY_MAX_DELAY_MS..=MAX_OUTBOX_RETRY_MAX_DELAY_MS)
            .contains(&self.retry_max_delay_ms)
        {
            return Err(format!(
                "outbox.retry_max_delay_ms 必须在 {MIN_OUTBOX_RETRY_MAX_DELAY_MS}..={MAX_OUTBOX_RETRY_MAX_DELAY_MS} 之间"
            ));
        }
        if self.retry_base_delay_ms > self.retry_max_delay_ms {
            return Err("outbox.retry_base_delay_ms 不能大于 outbox.retry_max_delay_ms".to_owned());
        }
        Ok(())
    }
}
