//! 熔断端口、结果快照与无操作实现。

use super::super::keys::CircuitKey;
use crate::harness::provider::ProviderError;

/// 熔断器对外状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitBreakerState {
    /// 正常放行并统计结果。
    Closed,
    /// 打开状态，快速拒绝请求。
    Open,
    /// 半开状态，仅允许有限探测。
    HalfOpen,
}

impl CircuitBreakerState {
    /// 返回稳定状态名称。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open => "open",
            Self::HalfOpen => "half_open",
        }
    }
}

/// 一次已放行调用的最终结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitOutcome {
    /// 调用成功（或上游可达的非健康类错误）。
    Success,
    /// 可重试的 Provider 故障。
    Failure,
    /// 调用被取消；半开探测会保守重开电路。
    Cancelled,
}

/// 熔断器放行许可；由 `try_acquire` 返回并交回 `record`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CircuitPermit {
    key: CircuitKey,
    generation: u32,
    probe: bool,
}

impl CircuitPermit {
    /// 创建放行许可；外部实现可通过该构造函数返回自定义许可。
    pub fn new(key: CircuitKey, generation: u32, probe: bool) -> Self {
        Self {
            key,
            generation,
            probe,
        }
    }

    /// 许可对应的熔断 key。
    pub fn key(&self) -> &CircuitKey {
        &self.key
    }

    /// 许可对应的状态代际；用于忽略跨代际的陈旧结果。
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// 是否为半开探测许可。
    pub fn is_probe(&self) -> bool {
        self.probe
    }
}

/// 熔断状态快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CircuitSnapshot {
    /// 当前状态。
    pub state: CircuitBreakerState,
    /// 距冷却结束的剩余毫秒数；非打开状态为 0。
    pub retry_after_ms: u64,
}

/// Provider 熔断端口。
///
/// 实现必须按 key 隔离状态，`try_acquire` 拒绝时返回
/// [`ProviderError::CircuitOpen`]；`record` 必须忽略代际已过期的许可。
pub trait CircuitBreaker: Send + Sync {
    /// 尝试获取一次逻辑调用的放行许可。
    fn try_acquire(&self, key: &CircuitKey, now_ms: u64) -> Result<CircuitPermit, ProviderError>;

    /// 记录一次已放行调用的结果。
    fn record(&self, permit: CircuitPermit, outcome: CircuitOutcome, now_ms: u64);

    /// 读取指定 key 的当前熔断状态快照。
    fn snapshot(&self, key: &CircuitKey, now_ms: u64) -> CircuitSnapshot;
}

/// 无操作熔断器；用于禁用熔断与测试替身。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopCircuitBreaker;

impl CircuitBreaker for NoopCircuitBreaker {
    fn try_acquire(&self, key: &CircuitKey, _now_ms: u64) -> Result<CircuitPermit, ProviderError> {
        Ok(CircuitPermit::new(key.clone(), 0, false))
    }

    fn record(&self, _permit: CircuitPermit, _outcome: CircuitOutcome, _now_ms: u64) {}

    fn snapshot(&self, _key: &CircuitKey, _now_ms: u64) -> CircuitSnapshot {
        CircuitSnapshot {
            state: CircuitBreakerState::Closed,
            retry_after_ms: 0,
        }
    }
}
