//! 后台 Hook 任务槽位：以原子 CAS 限制并发且支持运行期配置热更新。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::harness::telemetry::TelemetrySink;

use super::event::HookEvent;

const BACKGROUND_DROPPED_METRIC: &str = "hook.background.dropped";
const EVENT_ATTR: &str = "event";

/// 后台任务限流器；不持有跨 await 锁，槽位由 RAII guard 释放。
#[derive(Clone, Default)]
pub(super) struct BackgroundLimiter {
    in_flight: Arc<AtomicUsize>,
    telemetry: Option<Arc<dyn TelemetrySink>>,
}

impl BackgroundLimiter {
    /// 创建限流器并可绑定遥测接收器。
    pub(super) fn new(telemetry: Option<Arc<dyn TelemetrySink>>) -> Self {
        Self {
            in_flight: Arc::new(AtomicUsize::new(0)),
            telemetry,
        }
    }

    /// 尝试占用一个后台任务槽位；超过上限时记录丢弃指标并返回 `None`。
    pub(super) fn try_acquire(&self, max: usize, event: HookEvent) -> Option<BackgroundSlot> {
        let limit = max.max(1);
        let mut current = self.in_flight.load(Ordering::Acquire);
        loop {
            if current >= limit {
                if let Some(telemetry) = &self.telemetry {
                    telemetry.counter(
                        BACKGROUND_DROPPED_METRIC,
                        1,
                        &[(EVENT_ATTR, event.as_str())],
                    );
                }
                return None;
            }
            match self.in_flight.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(BackgroundSlot {
                        in_flight: Arc::clone(&self.in_flight),
                    });
                }
                Err(actual) => current = actual,
            }
        }
    }
}

/// 后台任务槽位 guard；任务结束或取消时自动递减计数。
pub(super) struct BackgroundSlot {
    in_flight: Arc<AtomicUsize>,
}

impl Drop for BackgroundSlot {
    fn drop(&mut self) {
        self.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}
