//! 后台任务配置：输出环上限、并发上限与单次等待上限。

use serde::{Deserialize, Serialize};

/// 默认输出环上限（字节）。
pub const DEFAULT_BACKGROUND_MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// 输出环允许的最小值（字节）。
pub const MIN_BACKGROUND_MAX_OUTPUT_BYTES: usize = 1_024;
/// 输出环允许的最大值（字节）。
pub const MAX_BACKGROUND_MAX_OUTPUT_BYTES: usize = 1024 * 1024;
/// 默认并发上限。
pub const DEFAULT_BACKGROUND_MAX_CONCURRENT: usize = 4;
/// 并发上限允许的最大值。
pub const MAX_BACKGROUND_MAX_CONCURRENT: usize = 16;
/// 默认单次等待输出上限（毫秒），对齐 DeepSeek `waitTimeoutMs` 默认值。
pub const DEFAULT_BACKGROUND_MAX_WAIT_MS: u64 = 30_000;
/// 单次等待输出上限允许的最小值（毫秒）。
pub const MIN_BACKGROUND_MAX_WAIT_MS: u64 = 100;
/// 单次等待输出上限允许的最大值（毫秒），对齐 DeepSeek `maxWaitTimeoutMs` 默认值。
pub const MAX_BACKGROUND_MAX_WAIT_MS: u64 = 600_000;

/// 后台任务运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundSettings {
    /// 单个任务保留的输出字节上限（环形缓冲，超出丢弃最旧）。
    pub max_output_bytes: usize,
    /// 同时运行的后台任务数量上限。
    pub max_concurrent: usize,
    /// 单次 `background_output` 有限等待（`wait_ms`）的上限（毫秒）。
    pub max_wait_ms: u64,
    /// 任务完成后是否自动注入结果并唤醒空闲会话。
    pub auto_deliver: bool,
}

impl Default for BackgroundSettings {
    fn default() -> Self {
        Self {
            max_output_bytes: DEFAULT_BACKGROUND_MAX_OUTPUT_BYTES,
            max_concurrent: DEFAULT_BACKGROUND_MAX_CONCURRENT,
            max_wait_ms: DEFAULT_BACKGROUND_MAX_WAIT_MS,
            auto_deliver: true,
        }
    }
}

impl BackgroundSettings {
    /// 校验范围。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_output_bytes < MIN_BACKGROUND_MAX_OUTPUT_BYTES
            || self.max_output_bytes > MAX_BACKGROUND_MAX_OUTPUT_BYTES
        {
            return Err(format!(
                "tools.background_max_output_bytes 必须在 {MIN_BACKGROUND_MAX_OUTPUT_BYTES}..={MAX_BACKGROUND_MAX_OUTPUT_BYTES} 之间"
            ));
        }
        if self.max_concurrent == 0 || self.max_concurrent > MAX_BACKGROUND_MAX_CONCURRENT {
            return Err(format!(
                "tools.background_max_concurrent 必须在 1..={MAX_BACKGROUND_MAX_CONCURRENT} 之间"
            ));
        }
        if self.max_wait_ms < MIN_BACKGROUND_MAX_WAIT_MS
            || self.max_wait_ms > MAX_BACKGROUND_MAX_WAIT_MS
        {
            return Err(format!(
                "tools.background_max_wait_ms 必须在 {MIN_BACKGROUND_MAX_WAIT_MS}..={MAX_BACKGROUND_MAX_WAIT_MS} 之间"
            ));
        }
        Ok(())
    }
}
