//! Harness 运行参数与默认值。
//!
//! 预算、超时、文件读取上限与输出截断阈值都属于可调配置，
//! 后续可由用户设置、项目设置或 Agent Profile 覆盖。

use oc_agent::AgentSettings;
use serde::{Deserialize, Serialize};

/// 未配置模型时使用的默认模型标识。
pub const DEFAULT_MODEL_ID: &str = "gpt-4o-mini";
/// 默认系统提示词；后续可由用户、项目或模式能力包覆盖。
pub const DEFAULT_SYSTEM_PROMPT: &str = "你是 OpenCreative 的本地编码助手。请先理解工作区，再使用工具完成任务；修改文件前优先阅读相关代码，并在完成后如实报告结果。";
/// 单条本地命令的默认超时时间（毫秒）。
pub const DEFAULT_COMMAND_TIMEOUT_MS: u64 = 120_000;
/// 单次 `read_file` 默认最多读取的字节数。
pub const DEFAULT_MAX_FILE_READ_BYTES: usize = 256 * 1024;
/// 工具输出进入模型上下文前允许保留的最大字符数。
pub const DEFAULT_MAX_TOOL_OUTPUT_CHARS: usize = 32 * 1024;
/// `list_dir` 默认最多返回的目录项数量。
pub const DEFAULT_MAX_LIST_ENTRIES: usize = 1_000;
/// 默认模型上下文窗口估算上限（token）。
pub const DEFAULT_CONTEXT_WINDOW_TOKENS: u64 = 128_000;
/// 默认保留给模型输出与工具结果的 token 预算。
pub const DEFAULT_RESERVE_TOKENS: u64 = 16_000;
/// 压缩时尽量保留的最近消息 token 预算。
pub const DEFAULT_KEEP_RECENT_TOKENS: u64 = 20_000;
/// 压缩摘要输入文本的最大字符数。
pub const DEFAULT_MAX_COMPACTION_INPUT_CHARS: usize = 64 * 1024;

/// Harness 运行时设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSettings {
    /// 请求 Provider 时使用的默认模型标识。
    pub default_model: String,
    /// 每次模型请求注入的系统提示词。
    pub system_prompt: String,
    /// Agent 状态机与未来 Agent Profile 共享的预算设置。
    pub agent: AgentSettings,
    /// 单条命令超时时间，单位为毫秒。
    pub command_timeout_ms: u64,
    /// 单次读取文件的最大字节数。
    pub max_file_read_bytes: usize,
    /// 工具结果进入上下文前的最大字符数。
    pub max_tool_output_chars: usize,
    /// 单次目录列举的最大条目数。
    pub max_list_entries: usize,
    /// 是否在模型上下文接近阈值时自动触发压缩。
    pub auto_compact: bool,
    /// 模型上下文窗口估算上限。
    pub context_window_tokens: u64,
    /// 为模型输出预留的 token 预算。
    pub reserve_tokens: u64,
    /// 压缩时保留最近消息的 token 预算。
    pub keep_recent_tokens: u64,
    /// 生成压缩摘要时传给模型的最大字符数。
    pub max_compaction_input_chars: usize,
}

impl Default for HarnessSettings {
    fn default() -> Self {
        Self {
            default_model: DEFAULT_MODEL_ID.to_owned(),
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_owned(),
            agent: AgentSettings::default(),
            command_timeout_ms: DEFAULT_COMMAND_TIMEOUT_MS,
            max_file_read_bytes: DEFAULT_MAX_FILE_READ_BYTES,
            max_tool_output_chars: DEFAULT_MAX_TOOL_OUTPUT_CHARS,
            max_list_entries: DEFAULT_MAX_LIST_ENTRIES,
            auto_compact: true,
            context_window_tokens: DEFAULT_CONTEXT_WINDOW_TOKENS,
            reserve_tokens: DEFAULT_RESERVE_TOKENS,
            keep_recent_tokens: DEFAULT_KEEP_RECENT_TOKENS,
            max_compaction_input_chars: DEFAULT_MAX_COMPACTION_INPUT_CHARS,
        }
    }
}

impl HarnessSettings {
    /// 校验配置范围与组合约束。
    pub fn validate(&self) -> Result<(), HarnessSettingsError> {
        if self.default_model.trim().is_empty() {
            return Err(HarnessSettingsError::EmptyDefaultModel);
        }
        if self.system_prompt.trim().is_empty() {
            return Err(HarnessSettingsError::EmptySystemPrompt);
        }
        if self.agent.max_model_calls == 0 {
            return Err(HarnessSettingsError::ZeroModelBudget);
        }
        if self.command_timeout_ms == 0 {
            return Err(HarnessSettingsError::ZeroCommandTimeout);
        }
        if self.max_file_read_bytes == 0 {
            return Err(HarnessSettingsError::ZeroFileReadLimit);
        }
        if self.max_tool_output_chars == 0 {
            return Err(HarnessSettingsError::ZeroToolOutputLimit);
        }
        if self.max_list_entries == 0 {
            return Err(HarnessSettingsError::ZeroListEntryLimit);
        }
        let effective_limit = self.effective_context_limit();
        if effective_limit == 0 {
            return Err(HarnessSettingsError::InvalidContextWindow);
        }
        if self.keep_recent_tokens == 0 || self.keep_recent_tokens >= effective_limit {
            return Err(HarnessSettingsError::InvalidKeepRecentTokens);
        }
        if self.max_compaction_input_chars == 0 {
            return Err(HarnessSettingsError::ZeroCompactionInputLimit);
        }
        Ok(())
    }

    /// 返回扣除输出预留后的可用上下文 token 预算。
    pub fn effective_context_limit(&self) -> u64 {
        self.context_window_tokens
            .saturating_sub(self.reserve_tokens)
    }
}

/// HarnessSettings 校验失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarnessSettingsError {
    /// 默认模型标识为空。
    #[error("default_model 不能为空")]
    EmptyDefaultModel,
    /// 系统提示词为空。
    #[error("system_prompt 不能为空")]
    EmptySystemPrompt,
    /// 模型步数预算为 0。
    #[error("agent.max_model_calls 必须大于 0")]
    ZeroModelBudget,
    /// 命令超时未配置。
    #[error("command_timeout_ms 必须大于 0")]
    ZeroCommandTimeout,
    /// 文件读取上限无效。
    #[error("max_file_read_bytes 必须大于 0")]
    ZeroFileReadLimit,
    /// 工具输出上限无效。
    #[error("max_tool_output_chars 必须大于 0")]
    ZeroToolOutputLimit,
    /// 目录列举上限无效。
    #[error("max_list_entries 必须大于 0")]
    ZeroListEntryLimit,
    /// 上下文窗口必须大于输出预留。
    #[error("context_window_tokens 必须大于 reserve_tokens")]
    InvalidContextWindow,
    /// 保留预算必须大于 0 且小于有效上下文窗口。
    #[error("keep_recent_tokens 必须大于 0 且小于有效上下文窗口")]
    InvalidKeepRecentTokens,
    /// 压缩输入上限无效。
    #[error("max_compaction_input_chars 必须大于 0")]
    ZeroCompactionInputLimit,
}

#[cfg(test)]
mod tests {
    use super::HarnessSettings;

    #[test]
    fn default_harness_settings_are_valid() {
        assert!(HarnessSettings::default().validate().is_ok());
    }
}
