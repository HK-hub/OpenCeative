//! 恢复分类与策略端口。

use std::future::Future;
use std::pin::Pin;

use crate::harness::error::HarnessError;

use super::settings::RecoverySettings;
use super::types::{FailureKind, RecoveryDecision, RecoveryState};

/// 恢复异步结果类型（保留给扩展策略/执行器）。
pub type RecoveryFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 失败分类端口。
pub trait FailureClassifier: Send + Sync {
    /// 对 Harness 错误做稳定分类。
    fn classify_error(&self, error: &HarnessError) -> FailureKind;
    /// 对 Provider finish reason 做截断/内容阻断分类。
    fn classify_finish_reason(&self, reason: Option<&str>) -> Option<FailureKind>;
}

/// 恢复策略输入。
pub struct RecoveryInput<'a> {
    /// 稳定失败分类。
    pub failure: FailureKind,
    /// 当前 turn 恢复状态。
    pub state: &'a RecoveryState,
    /// 恢复配置。
    pub settings: &'a RecoverySettings,
    /// Provider 层已发生的尝试次数；未知时按 1 处理。
    pub provider_attempts: u32,
    /// Provider 原始 finish reason。
    pub finish_reason: Option<&'a str>,
    /// 是否允许过载时切换 fallback 模型；显式锁定模型为 false。
    pub allow_model_fallback: bool,
}

/// 恢复策略端口。
pub trait RecoveryPolicy: Send + Sync {
    /// 根据分类、状态与配置决定最小恢复动作。
    fn decide(&self, input: RecoveryInput<'_>) -> RecoveryDecision;
}
