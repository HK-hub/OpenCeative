//! 基于 `atomic-circuit-breaker` 的 Provider 熔断实现。
//!
//! 每个 key 懒创建独立锁自由状态机；本项目 `Clock` 的毫秒值在调用边界
//! 转为纳秒传入，确保半开冷却与测试时钟可精确控制。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use atomic_circuit_breaker::{
    CircuitBreaker as CircuitCore, CircuitBreakerConfig as CircuitCoreConfig,
    CircuitState as CircuitCoreState,
};

use crate::harness::provider::ProviderError;

use super::super::keys::CircuitKey;
use super::super::settings::{CircuitBreakerSettings, ProviderResilienceSettingsError};
use super::port::{
    CircuitBreaker, CircuitBreakerState, CircuitOutcome, CircuitPermit, CircuitSnapshot,
};

/// 锁自由、按 key 隔离的 Provider 熔断实现。
pub struct AtomicCircuitBreaker {
    config: CircuitCoreConfig,
    breakers: Mutex<HashMap<CircuitKey, Arc<CircuitCore>>>,
}

impl AtomicCircuitBreaker {
    /// 校验设置并创建熔断实现；配置错误在创建时显式失败。
    pub fn new(settings: &CircuitBreakerSettings) -> Result<Self, ProviderResilienceSettingsError> {
        settings.validate()?;
        let config = build_core_config(settings)?;
        CircuitCore::new(config).map_err(|error| {
            ProviderResilienceSettingsError::InvalidCircuitConfiguration(error.to_string())
        })?;
        Ok(Self {
            config,
            breakers: Mutex::new(HashMap::new()),
        })
    }

    fn breaker_for(&self, key: &CircuitKey) -> Result<Arc<CircuitCore>, ProviderError> {
        let mut breakers = self
            .breakers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = breakers.get(key) {
            return Ok(Arc::clone(existing));
        }
        let breaker = Arc::new(
            CircuitCore::new(self.config)
                .map_err(|error| ProviderError::Protocol(format!("熔断器配置无效：{error}")))?,
        );
        breakers.insert(key.clone(), Arc::clone(&breaker));
        Ok(breaker)
    }

    fn existing_breaker(&self, key: &CircuitKey) -> Option<Arc<CircuitCore>> {
        self.breakers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            .cloned()
    }
}

impl CircuitBreaker for AtomicCircuitBreaker {
    fn try_acquire(&self, key: &CircuitKey, now_ms: u64) -> Result<CircuitPermit, ProviderError> {
        let breaker = self.breaker_for(key)?;
        let decision = breaker.try_acquire_at_ns(ms_to_ns(now_ms));
        if !decision.is_allowed() {
            return Err(ProviderError::CircuitOpen {
                retry_after_ms: Some(ns_to_ms_ceil(decision.get_retry_after_ns())),
            });
        }
        Ok(CircuitPermit::new(
            key.clone(),
            decision.get_generation(),
            decision.is_probe(),
        ))
    }

    fn record(&self, permit: CircuitPermit, outcome: CircuitOutcome, now_ms: u64) {
        let Some(breaker) = self.existing_breaker(permit.key()) else {
            return;
        };
        if breaker.generation() != permit.generation() {
            return;
        }
        let now_ns = ms_to_ns(now_ms);
        match outcome {
            CircuitOutcome::Success => breaker.record_success_at_ns(now_ns),
            CircuitOutcome::Failure => breaker.record_failure_at_ns(now_ns),
            CircuitOutcome::Cancelled => {
                if permit.is_probe() {
                    breaker.record_failure_at_ns(now_ns);
                }
            }
        }
    }

    fn snapshot(&self, key: &CircuitKey, now_ms: u64) -> CircuitSnapshot {
        let Some(breaker) = self.existing_breaker(key) else {
            return CircuitSnapshot {
                state: CircuitBreakerState::Closed,
                retry_after_ms: 0,
            };
        };
        let snapshot = breaker.snapshot_at_ns(ms_to_ns(now_ms));
        CircuitSnapshot {
            state: map_state(snapshot.get_state()),
            retry_after_ms: ns_to_ms_ceil(snapshot.get_retry_after_ns()),
        }
    }
}

fn build_core_config(
    settings: &CircuitBreakerSettings,
) -> Result<CircuitCoreConfig, ProviderResilienceSettingsError> {
    let threshold = u16::try_from(settings.failure_threshold).map_err(|_| {
        ProviderResilienceSettingsError::CircuitFailureThreshold {
            value: settings.failure_threshold,
            max: u32::from(u16::MAX),
        }
    })?;
    let config = CircuitCoreConfig::new()
        .with_failure_threshold(None)
        .with_failure_rate_bps(None)
        .with_consecutive_failure_threshold(Some(threshold))
        .with_cooldown(Duration::from_millis(settings.open_duration_ms))
        .map_err(|error| {
            ProviderResilienceSettingsError::InvalidCircuitConfiguration(error.to_string())
        })?
        .with_half_open_max_probes(settings.half_open_max_calls)
        .with_half_open_success_threshold(settings.half_open_success_threshold);
    config.validate().map_err(|error| {
        ProviderResilienceSettingsError::InvalidCircuitConfiguration(error.to_string())
    })?;
    Ok(config)
}

fn map_state(state: CircuitCoreState) -> CircuitBreakerState {
    match state {
        CircuitCoreState::Closed => CircuitBreakerState::Closed,
        CircuitCoreState::Open => CircuitBreakerState::Open,
        CircuitCoreState::HalfOpen => CircuitBreakerState::HalfOpen,
    }
}

fn ms_to_ns(now_ms: u64) -> u64 {
    now_ms.saturating_mul(1_000_000)
}

fn ns_to_ms_ceil(ns: u64) -> u64 {
    ns.div_ceil(1_000_000)
}
