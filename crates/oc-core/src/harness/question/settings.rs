//! 用户提问配置：开关与等待超时。

use serde::{Deserialize, Serialize};

/// 默认等待超时：不超时，一直等待用户作答。
pub const DEFAULT_QUESTION_TIMEOUT_MS: Option<u64> = None;
/// 配置值 `question.timeout_ms = 0` 表示关闭超时。
pub const QUESTION_TIMEOUT_DISABLED_MS: u64 = 0;
/// 最小等待超时：1 秒。
pub const MIN_QUESTION_TIMEOUT_MS: u64 = 1_000;
/// 最大等待超时：24 小时。
pub const MAX_QUESTION_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1_000;

/// 用户提问配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuestionSettings {
    /// 是否启用 `ask_user_question` 工具。
    pub enabled: bool,
    /// 等待用户回答的超时毫秒数；`None` 表示一直等待用户作答。
    pub timeout_ms: Option<u64>,
}

impl Default for QuestionSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            timeout_ms: DEFAULT_QUESTION_TIMEOUT_MS,
        }
    }
}

/// 用户提问配置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuestionSettingsError {
    /// 超时不在允许范围内（只允许未设置或 1000..=86400000 毫秒）。
    #[error(
        "question.timeout_ms 必须为 0（不超时）或位于 {MIN_QUESTION_TIMEOUT_MS}..={MAX_QUESTION_TIMEOUT_MS} 毫秒范围内"
    )]
    InvalidTimeout,
}

impl QuestionSettings {
    /// 校验超时范围。
    pub fn validate(&self) -> Result<(), QuestionSettingsError> {
        if let Some(timeout_ms) = self.timeout_ms
            && !(MIN_QUESTION_TIMEOUT_MS..=MAX_QUESTION_TIMEOUT_MS).contains(&timeout_ms)
        {
            return Err(QuestionSettingsError::InvalidTimeout);
        }
        Ok(())
    }
}
