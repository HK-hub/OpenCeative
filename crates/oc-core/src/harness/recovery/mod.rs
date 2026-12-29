//! 错误恢复子系统：分类失败、选择最小恢复动作并维护单 turn 恢复状态。
//!
//! 设计边界：
//! - `classifier` 只做稳定分类，不执行 IO；
//! - `policy` 只根据分类、状态与配置给出动作，不执行 IO；
//! - AgentLoop 与 ToolExecutor 负责执行动作并追加事件/指标；
//! - Provider 层已有的限流/重试/熔断仍负责线级瞬态恢复，本层不重复叠加。

mod classifier;
mod policy;
mod ports;
mod settings;
mod types;

pub use classifier::DefaultFailureClassifier;
pub use policy::{DefaultRecoveryPolicy, retry_delay_ms};
pub use ports::{FailureClassifier, RecoveryFuture, RecoveryInput, RecoveryPolicy};
pub use settings::{
    DEFAULT_ESCALATED_MAX_OUTPUT_TOKENS, DEFAULT_MAX_OUTPUT_CONTINUATIONS,
    DEFAULT_MAX_STREAM_RETRIES, DEFAULT_OVERLOAD_FALLBACK_THRESHOLD, DEFAULT_RECOVERY_ENABLED,
    DEFAULT_RECOVERY_RETRY_BASE_DELAY_MS, DEFAULT_RECOVERY_RETRY_MAX_DELAY_MS,
    DEFAULT_TOOL_FAILURE_THRESHOLD, MAX_ESCALATED_MAX_OUTPUT_TOKENS,
    MAX_OUTPUT_CONTINUATIONS_LIMIT, MAX_RECOVERY_RETRY_DELAY_MS, MAX_STREAM_RETRIES_LIMIT,
    MAX_TOOL_FAILURE_THRESHOLD, MIN_ESCALATED_MAX_OUTPUT_TOKENS, MIN_RECOVERY_RETRY_BASE_DELAY_MS,
    RecoverySettings, RecoverySettingsError,
};
pub use types::{
    CONTINUATION_PROMPT, EMPTY_RESPONSE_PROMPT, FailureKind, RecoveryAction, RecoveryDecision,
    RecoveryReason, RecoveryState,
};
