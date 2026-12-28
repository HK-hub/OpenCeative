//! 压缩触发端口、触发原因与默认策略。
//!
//! 自动阈值压缩与 Provider 溢出恢复共享同一判定入口；手动压缩由
//! `session.compact` 直接发起并携带 [`CompactionReason::Manual`]。默认策略
//! 仅负责判定，不读取仓储、不调用 Provider，也不写任何持久化状态。

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::harness::settings::HarnessSettings;

/// 压缩触发原因；写入压缩快照、事件与遥测。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionReason {
    /// 请求前估算 token 达到有效上下文上限。
    AutoThreshold,
    /// 用户通过 `session.compact` 手动请求。
    Manual,
    /// Provider 返回上下文超限后的自动恢复。
    OverflowRecovery,
}

impl CompactionReason {
    /// 返回稳定的下划线字符串，用于快照、事件与指标。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AutoThreshold => "auto_threshold",
            Self::Manual => "manual",
            Self::OverflowRecovery => "overflow_recovery",
        }
    }
}

/// 触发策略可观察的信号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionSignal {
    /// 模型请求即将发出，携带当前上下文估算 token 数。
    BeforeModelRequest {
        /// 当前上下文估算 token 数。
        estimated_tokens: u64,
    },
    /// Provider 已拒绝请求并分类为上下文超限。
    ProviderOverflow,
}

/// 自动压缩触发策略端口。
pub trait CompactionTrigger: Send + Sync {
    /// 评估信号；返回 `Some(reason)` 表示应执行压缩。
    fn evaluate(&self, signal: CompactionSignal) -> Option<CompactionReason>;
}

/// 默认触发器：请求前按有效上限触发，Provider 溢出时触发一次恢复。
#[derive(Debug, Clone, Copy)]
pub struct ThresholdCompactionTrigger {
    effective_context_limit_tokens: u64,
}

impl ThresholdCompactionTrigger {
    /// 使用扣除输出预留后的有效上下文上限创建触发器。
    pub fn new(effective_context_limit_tokens: u64) -> Self {
        Self {
            effective_context_limit_tokens,
        }
    }
}

impl CompactionTrigger for ThresholdCompactionTrigger {
    fn evaluate(&self, signal: CompactionSignal) -> Option<CompactionReason> {
        match signal {
            CompactionSignal::BeforeModelRequest { estimated_tokens }
                if estimated_tokens >= self.effective_context_limit_tokens =>
            {
                Some(CompactionReason::AutoThreshold)
            }
            CompactionSignal::ProviderOverflow => Some(CompactionReason::OverflowRecovery),
            CompactionSignal::BeforeModelRequest { .. } => None,
        }
    }
}

/// 禁用自动压缩与溢出恢复的策略；手动压缩不受影响。
#[derive(Debug, Default, Clone, Copy)]
pub struct DisabledCompactionTrigger;

impl CompactionTrigger for DisabledCompactionTrigger {
    fn evaluate(&self, _signal: CompactionSignal) -> Option<CompactionReason> {
        None
    }
}

/// 根据 Harness 设置构建默认压缩触发器。
///
/// `harness.auto_compact` 是自动阈值压缩与溢出恢复的统一开关；关闭时
/// 返回禁用策略，手动 `session.compact` 仍由 RPC 独立执行。
pub fn build_compaction_trigger(settings: &HarnessSettings) -> Arc<dyn CompactionTrigger> {
    if settings.auto_compact {
        Arc::new(ThresholdCompactionTrigger::new(
            settings.effective_context_limit(),
        ))
    } else {
        Arc::new(DisabledCompactionTrigger)
    }
}
