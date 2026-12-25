//! 时间与标识生成端口。
//!
//! 领域与运行时通过 [`Clock`]、[`IdGenerator`] 获取时间与 ID，
//! 便于测试注入确定性时间与标识。

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// 时钟端口；统一返回 UTC Unix 毫秒。
pub trait Clock: Send + Sync {
    /// 当前 UTC Unix 毫秒时间戳。
    fn now_ms(&self) -> u64;
}

/// 系统时钟实现。
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0)
    }
}

/// 可手动推进的测试时钟。
#[derive(Debug)]
pub struct ManualClock {
    now_ms: Mutex<u64>,
}

impl ManualClock {
    /// 使用指定初始时间创建测试时钟。
    pub fn new(now_ms: u64) -> Self {
        Self {
            now_ms: Mutex::new(now_ms),
        }
    }

    /// 将时钟推进指定毫秒数。
    pub fn advance_ms(&self, delta_ms: u64) {
        let mut now = self
            .now_ms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *now = now.saturating_add(delta_ms);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        *self
            .now_ms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// 标识生成端口。
pub trait IdGenerator: Send + Sync {
    /// 生成新的全局唯一标识。
    fn new_id(&self) -> String;
}

/// 基于 UUID v4 的标识生成器。
#[derive(Debug, Default, Clone, Copy)]
pub struct UuidIdGenerator;

impl IdGenerator for UuidIdGenerator {
    fn new_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}
