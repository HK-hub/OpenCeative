//! Provider 熔断端口与实现装配。
//!
//! 默认实现复用 `atomic-circuit-breaker` 的锁自由状态机与 CAS 半开探测；
//! 装饰器把 Provider 调用与流式结果映射为熔断结果，并响应取消语义。

mod atomic;
mod port;
mod provider;

pub use atomic::AtomicCircuitBreaker;
pub use port::{
    CircuitBreaker, CircuitBreakerState, CircuitOutcome, CircuitPermit, CircuitSnapshot,
    NoopCircuitBreaker,
};
pub use provider::CircuitBreakingProvider;
