//! 错误恢复配置：可调阈值全部来自配置中心。

use serde::{Deserialize, Serialize};

/// 恢复默认开启。
pub const DEFAULT_RECOVERY_ENABLED: bool = true;
/// 输出截断后的首次升级上限。
pub const DEFAULT_ESCALATED_MAX_OUTPUT_TOKENS: u64 = 64_000;
/// 输出截断后允许的续写次数。
pub const DEFAULT_MAX_OUTPUT_CONTINUATIONS: u32 = 3;
/// 529 过载触发 fallback 的尝试阈值。
pub const DEFAULT_OVERLOAD_FALLBACK_THRESHOLD: u32 = 3;
/// 同一工具参数连续失败的阈值。
pub const DEFAULT_TOOL_FAILURE_THRESHOLD: u32 = 3;
/// 流中断恢复次数。
pub const DEFAULT_MAX_STREAM_RETRIES: u32 = 2;
/// 恢复重试基础延迟。
pub const DEFAULT_RECOVERY_RETRY_BASE_DELAY_MS: u64 = 500;
/// 恢复重试最大延迟。
pub const DEFAULT_RECOVERY_RETRY_MAX_DELAY_MS: u64 = 32_000;
/// 升级输出上限的合法下界。
pub const MIN_ESCALATED_MAX_OUTPUT_TOKENS: u64 = 1_024;
/// 升级输出上限的合法上界。
pub const MAX_ESCALATED_MAX_OUTPUT_TOKENS: u64 = 1_000_000;
/// 续写次数上限。
pub const MAX_OUTPUT_CONTINUATIONS_LIMIT: u32 = 10;
/// 流恢复次数上限。
pub const MAX_STREAM_RETRIES_LIMIT: u32 = 10;
/// 工具失败环阈值上限。
pub const MAX_TOOL_FAILURE_THRESHOLD: u32 = 10;
/// 恢复基础延迟下界。
pub const MIN_RECOVERY_RETRY_BASE_DELAY_MS: u64 = 50;
/// 恢复最大延迟上界。
pub const MAX_RECOVERY_RETRY_DELAY_MS: u64 = 600_000;
/// fallback 模型标识最大字符数。
pub const MAX_FALLBACK_MODEL_CHARS: usize = 256;
/// fallback 模型链允许的最大条目数。
pub const MAX_FALLBACK_MODELS: usize = 8;

/// Harness 错误恢复设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoverySettings {
    /// 是否启用 harness 级恢复。
    pub enabled: bool,
    /// 输出截断首次升级的 token 上限。
    pub escalated_max_output_tokens: u64,
    /// 输出截断续写次数。
    pub max_output_continuations: u32,
    /// 529 过载触发 fallback 的阈值。
    pub overload_fallback_threshold: u32,
    /// 过载 fallback 模型链（按顺序尝试，不重复）。
    pub fallback_models: Vec<String>,
    /// 同一工具参数连续失败阈值。
    pub tool_failure_threshold: u32,
    /// 流中断恢复次数。
    pub max_stream_retries: u32,
    /// 恢复重试基础延迟毫秒数。
    pub retry_base_delay_ms: u64,
    /// 恢复重试最大延迟毫秒数。
    pub retry_max_delay_ms: u64,
}

impl Default for RecoverySettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_RECOVERY_ENABLED,
            escalated_max_output_tokens: DEFAULT_ESCALATED_MAX_OUTPUT_TOKENS,
            max_output_continuations: DEFAULT_MAX_OUTPUT_CONTINUATIONS,
            overload_fallback_threshold: DEFAULT_OVERLOAD_FALLBACK_THRESHOLD,
            fallback_models: Vec::new(),
            tool_failure_threshold: DEFAULT_TOOL_FAILURE_THRESHOLD,
            max_stream_retries: DEFAULT_MAX_STREAM_RETRIES,
            retry_base_delay_ms: DEFAULT_RECOVERY_RETRY_BASE_DELAY_MS,
            retry_max_delay_ms: DEFAULT_RECOVERY_RETRY_MAX_DELAY_MS,
        }
    }
}

impl RecoverySettings {
    /// 校验范围与跨字段约束。
    pub fn validate(&self) -> Result<(), RecoverySettingsError> {
        if self.escalated_max_output_tokens < MIN_ESCALATED_MAX_OUTPUT_TOKENS
            || self.escalated_max_output_tokens > MAX_ESCALATED_MAX_OUTPUT_TOKENS
        {
            return Err(RecoverySettingsError::InvalidEscalatedOutputTokens);
        }
        if self.max_output_continuations > MAX_OUTPUT_CONTINUATIONS_LIMIT {
            return Err(RecoverySettingsError::InvalidContinuationLimit);
        }
        if !(1..=MAX_TOOL_FAILURE_THRESHOLD).contains(&self.overload_fallback_threshold) {
            return Err(RecoverySettingsError::InvalidOverloadThreshold);
        }
        if !(1..=MAX_TOOL_FAILURE_THRESHOLD).contains(&self.tool_failure_threshold) {
            return Err(RecoverySettingsError::InvalidToolFailureThreshold);
        }
        if self.max_stream_retries > MAX_STREAM_RETRIES_LIMIT {
            return Err(RecoverySettingsError::InvalidStreamRetryLimit);
        }
        if self.retry_base_delay_ms < MIN_RECOVERY_RETRY_BASE_DELAY_MS
            || self.retry_base_delay_ms > self.retry_max_delay_ms
            || self.retry_max_delay_ms > MAX_RECOVERY_RETRY_DELAY_MS
        {
            return Err(RecoverySettingsError::InvalidRetryDelays);
        }
        if self.fallback_models.len() > MAX_FALLBACK_MODELS {
            return Err(RecoverySettingsError::TooManyFallbackModels);
        }
        for model in &self.fallback_models {
            if model.trim().is_empty()
                || model.trim() != model
                || model.chars().count() > MAX_FALLBACK_MODEL_CHARS
                || model.chars().any(char::is_control)
            {
                return Err(RecoverySettingsError::InvalidFallbackModel);
            }
        }
        Ok(())
    }
}

/// 恢复设置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecoverySettingsError {
    /// 升级输出 token 上限越界。
    #[error(
        "recovery.escalated_max_output_tokens 必须在 {MIN_ESCALATED_MAX_OUTPUT_TOKENS}..={MAX_ESCALATED_MAX_OUTPUT_TOKENS} 之间"
    )]
    InvalidEscalatedOutputTokens,
    /// 续写次数越界。
    #[error("recovery.max_output_continuations 必须在 0..={MAX_OUTPUT_CONTINUATIONS_LIMIT} 之间")]
    InvalidContinuationLimit,
    /// 过载 fallback 阈值越界。
    #[error("recovery.overload_fallback_threshold 必须在 1..={MAX_TOOL_FAILURE_THRESHOLD} 之间")]
    InvalidOverloadThreshold,
    /// 工具失败阈值越界。
    #[error("recovery.tool_failure_threshold 必须在 1..={MAX_TOOL_FAILURE_THRESHOLD} 之间")]
    InvalidToolFailureThreshold,
    /// 流恢复次数越界。
    #[error("recovery.max_stream_retries 必须在 0..={MAX_STREAM_RETRIES_LIMIT} 之间")]
    InvalidStreamRetryLimit,
    /// 重试延迟组合无效。
    #[error(
        "recovery 重试延迟必须满足 {MIN_RECOVERY_RETRY_BASE_DELAY_MS} <= base <= max <= {MAX_RECOVERY_RETRY_DELAY_MS}"
    )]
    InvalidRetryDelays,
    /// fallback 模型标识无效。
    #[error(
        "recovery.fallback_models 条目必须非空、无控制字符且不超过 {MAX_FALLBACK_MODEL_CHARS} 字符"
    )]
    InvalidFallbackModel,
    /// fallback 链过长。
    #[error("recovery.fallback_models 不能超过 {MAX_FALLBACK_MODELS} 项")]
    TooManyFallbackModels,
}
