//! 故障注入触发门控：按调用序号确定性命中并统计注入次数。

use std::sync::atomic::{AtomicU32, Ordering};

/// 故障触发规则；调用序号从 1 开始。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// 仅命中第 `n` 次调用。
    Once(u32),
    /// 命中前 `n` 次调用（含第 `n` 次）。
    First(u32),
    /// 每次调用都命中。
    Always,
}

impl Trigger {
    fn matches(self, call: u32) -> bool {
        match self {
            Self::Once(target) => call == target,
            Self::First(count) => call <= count,
            Self::Always => true,
        }
    }
}

/// 故障注入门控：每个装饰器持有独立实例，记录调用与实际注入次数。
#[derive(Debug)]
pub struct FaultInjector {
    trigger: Trigger,
    calls: AtomicU32,
    injections: AtomicU32,
}

impl FaultInjector {
    /// 使用触发规则创建门控。
    #[must_use]
    pub fn new(trigger: Trigger) -> Self {
        Self {
            trigger,
            calls: AtomicU32::new(0),
            injections: AtomicU32::new(0),
        }
    }

    /// 记录一次调用并返回本次是否应注入故障。
    pub fn should_inject(&self) -> bool {
        let call = self.calls.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        let hit = self.trigger.matches(call);
        if hit {
            self.injections.fetch_add(1, Ordering::SeqCst);
        }
        hit
    }

    /// 返回已到达的调用次数。
    #[must_use]
    pub fn calls(&self) -> u32 {
        self.calls.load(Ordering::SeqCst)
    }

    /// 返回已注入故障的次数。
    #[must_use]
    pub fn injections(&self) -> u32 {
        self.injections.load(Ordering::SeqCst)
    }

    /// 返回创建时配置的触发规则。
    #[must_use]
    pub fn trigger(&self) -> Trigger {
        self.trigger
    }
}
