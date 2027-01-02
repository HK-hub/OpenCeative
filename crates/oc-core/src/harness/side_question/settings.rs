//! `/btw` 侧问配置与校验。

use serde::{Deserialize, Serialize};

/// 侧问默认问题最大字符数。
pub const DEFAULT_SIDE_QUESTION_MAX_QUESTION_CHARS: usize = 8_000;
/// 侧问问题最小字符数。
pub const MIN_SIDE_QUESTION_MAX_QUESTION_CHARS: usize = 1;
/// 侧问问题最大字符数上限。
pub const MAX_SIDE_QUESTION_MAX_QUESTION_CHARS: usize = 32_000;
/// 侧问默认输出 token 上限。
pub const DEFAULT_SIDE_QUESTION_MAX_OUTPUT_TOKENS: u64 = 2_048;
/// 侧问输出 token 最小值。
pub const MIN_SIDE_QUESTION_MAX_OUTPUT_TOKENS: u64 = 1;
/// 侧问输出 token 上限。
pub const MAX_SIDE_QUESTION_MAX_OUTPUT_TOKENS: u64 = 32_768;

/// `/btw` 侧问配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideQuestionSettings {
    /// 是否启用侧问。
    pub enabled: bool,
    /// 问题最大字符数。
    pub max_question_chars: usize,
    /// 单次输出 token 上限。
    pub max_output_tokens: u64,
}

impl Default for SideQuestionSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_question_chars: DEFAULT_SIDE_QUESTION_MAX_QUESTION_CHARS,
            max_output_tokens: DEFAULT_SIDE_QUESTION_MAX_OUTPUT_TOKENS,
        }
    }
}

impl SideQuestionSettings {
    /// 校验范围约束。
    pub fn validate(&self) -> Result<(), SideQuestionSettingsError> {
        if !(MIN_SIDE_QUESTION_MAX_QUESTION_CHARS..=MAX_SIDE_QUESTION_MAX_QUESTION_CHARS)
            .contains(&self.max_question_chars)
        {
            return Err(SideQuestionSettingsError::InvalidMaxQuestionChars);
        }
        if !(MIN_SIDE_QUESTION_MAX_OUTPUT_TOKENS..=MAX_SIDE_QUESTION_MAX_OUTPUT_TOKENS)
            .contains(&self.max_output_tokens)
        {
            return Err(SideQuestionSettingsError::InvalidMaxOutputTokens);
        }
        Ok(())
    }
}

/// 侧问配置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SideQuestionSettingsError {
    /// 问题字符上限无效。
    #[error(
        "side_question.max_question_chars 必须在 {MIN_SIDE_QUESTION_MAX_QUESTION_CHARS}..={MAX_SIDE_QUESTION_MAX_QUESTION_CHARS} 范围内"
    )]
    InvalidMaxQuestionChars,
    /// 输出 token 上限无效。
    #[error(
        "side_question.max_output_tokens 必须在 {MIN_SIDE_QUESTION_MAX_OUTPUT_TOKENS}..={MAX_SIDE_QUESTION_MAX_OUTPUT_TOKENS} 范围内"
    )]
    InvalidMaxOutputTokens,
}
