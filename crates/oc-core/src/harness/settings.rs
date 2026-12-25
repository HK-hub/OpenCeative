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
/// 网页抓取默认总超时（毫秒）。
pub const DEFAULT_WEB_FETCH_TIMEOUT_MS: u64 = 30_000;
/// 网页抓取响应体默认最大字节数。
pub const DEFAULT_WEB_FETCH_MAX_BYTES: usize = 5_000_000;
/// 网页抓取输出默认最大字符数。
pub const DEFAULT_WEB_FETCH_MAX_CHARS: usize = 100_000;
/// 网页抓取默认最大重定向次数。
pub const DEFAULT_WEB_FETCH_MAX_REDIRECTS: u32 = 10;
/// 网页抓取默认 User-Agent。
pub const DEFAULT_WEB_FETCH_USER_AGENT: &str =
    "OpenCreative/0.1 (+https://github.com/HK-hub/OpenCeative)";
/// 默认 Web 搜索 provider。
pub const DEFAULT_WEB_SEARCH_PROVIDER: &str = "brave";
/// 默认 Brave Search API 端点。
pub const DEFAULT_WEB_SEARCH_BASE_URL: &str = "https://api.search.brave.com/res/v1/web/search";
/// 默认 Web 搜索 API Key 凭据引用。
pub const DEFAULT_WEB_SEARCH_CREDENTIAL_REF: &str = "credential:env/BRAVE_API_KEY";
/// Web 搜索默认总超时（毫秒）。
pub const DEFAULT_WEB_SEARCH_TIMEOUT_MS: u64 = 30_000;
/// Web 搜索默认返回结果数。
pub const DEFAULT_WEB_SEARCH_MAX_RESULTS: usize = 10;
/// Web 搜索允许的最大结果数。
pub const MAX_WEB_SEARCH_RESULTS: usize = 20;
/// 网页抓取允许的最大重定向次数。
pub const MAX_WEB_FETCH_REDIRECTS: u32 = 50;
/// 网页抓取 User-Agent 允许的最大字节数。
pub const MAX_WEB_FETCH_USER_AGENT_LENGTH: usize = 512;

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
    /// 网页抓取总超时时间（毫秒）。
    pub web_fetch_timeout_ms: u64,
    /// 网页抓取响应体最大字节数。
    pub web_fetch_max_bytes: usize,
    /// 网页抓取输出最大字符数。
    pub web_fetch_max_chars: usize,
    /// 网页抓取最大重定向次数。
    pub web_fetch_max_redirects: u32,
    /// 网页抓取 User-Agent。
    pub web_fetch_user_agent: String,
    /// Web 搜索 provider。
    pub web_search_provider: String,
    /// Web 搜索 API 端点。
    pub web_search_base_url: String,
    /// Web 搜索 API Key 的凭据引用。
    pub web_search_credential_ref: String,
    /// Web 搜索总超时时间（毫秒）。
    pub web_search_timeout_ms: u64,
    /// Web 搜索返回结果数上限。
    pub web_search_max_results: usize,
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
            web_fetch_timeout_ms: DEFAULT_WEB_FETCH_TIMEOUT_MS,
            web_fetch_max_bytes: DEFAULT_WEB_FETCH_MAX_BYTES,
            web_fetch_max_chars: DEFAULT_WEB_FETCH_MAX_CHARS,
            web_fetch_max_redirects: DEFAULT_WEB_FETCH_MAX_REDIRECTS,
            web_fetch_user_agent: DEFAULT_WEB_FETCH_USER_AGENT.to_owned(),
            web_search_provider: DEFAULT_WEB_SEARCH_PROVIDER.to_owned(),
            web_search_base_url: DEFAULT_WEB_SEARCH_BASE_URL.to_owned(),
            web_search_credential_ref: DEFAULT_WEB_SEARCH_CREDENTIAL_REF.to_owned(),
            web_search_timeout_ms: DEFAULT_WEB_SEARCH_TIMEOUT_MS,
            web_search_max_results: DEFAULT_WEB_SEARCH_MAX_RESULTS,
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
        self.validate_web_settings()?;
        Ok(())
    }

    fn validate_web_settings(&self) -> Result<(), HarnessSettingsError> {
        if self.web_fetch_timeout_ms == 0 {
            return Err(HarnessSettingsError::InvalidWebFetch("timeout_ms"));
        }
        if self.web_fetch_max_bytes == 0 {
            return Err(HarnessSettingsError::InvalidWebFetch("max_bytes"));
        }
        if self.web_fetch_max_chars == 0 {
            return Err(HarnessSettingsError::InvalidWebFetch("max_chars"));
        }
        if self.web_fetch_max_redirects > MAX_WEB_FETCH_REDIRECTS {
            return Err(HarnessSettingsError::InvalidWebFetch("max_redirects"));
        }
        if self.web_fetch_user_agent.trim().is_empty()
            || self.web_fetch_user_agent.len() > MAX_WEB_FETCH_USER_AGENT_LENGTH
            || self.web_fetch_user_agent.contains(['\r', '\n'])
        {
            return Err(HarnessSettingsError::InvalidWebFetch("user_agent"));
        }
        if self.web_search_provider.trim().is_empty() {
            return Err(HarnessSettingsError::InvalidWebSearch("provider"));
        }
        if self.web_search_base_url.trim().is_empty() {
            return Err(HarnessSettingsError::InvalidWebSearch("base_url"));
        }
        if self.web_search_timeout_ms == 0 {
            return Err(HarnessSettingsError::InvalidWebSearch("timeout_ms"));
        }
        if self.web_search_max_results == 0 || self.web_search_max_results > MAX_WEB_SEARCH_RESULTS
        {
            return Err(HarnessSettingsError::InvalidWebSearch("max_results"));
        }
        if crate::harness::credentials::parse_credential_reference(&self.web_search_credential_ref)
            .is_err()
        {
            return Err(HarnessSettingsError::InvalidWebSearchCredential);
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
    /// Web 抓取配置无效。
    #[error("Web 抓取配置无效：{0}")]
    InvalidWebFetch(&'static str),
    /// Web 搜索配置无效。
    #[error("Web 搜索配置无效：{0}")]
    InvalidWebSearch(&'static str),
    /// Web 搜索凭据引用非法。
    #[error("web_search_credential_ref 必须是合法的 credential: 引用")]
    InvalidWebSearchCredential,
}
