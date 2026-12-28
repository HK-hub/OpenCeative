//! Harness 运行参数与默认值。
//!
//! 预算、超时、文件读取上限与输出截断阈值都属于可调配置，
//! 后续可由用户设置、项目设置或 Agent Profile 覆盖。

use oc_agent::{AgentSettings, AgentSettingsError};
use serde::{Deserialize, Serialize};

use crate::harness::background::BackgroundSettings;
use crate::harness::cron::CronSettings;
use crate::harness::execution::{
    DEFAULT_PTY_CAPTURE_BYTES, DEFAULT_TERMINAL_COLS, DEFAULT_TERMINAL_ROWS, MAX_PTY_CAPTURE_BYTES,
    MAX_TERMINAL_DIMENSION, MIN_PTY_CAPTURE_BYTES,
};
use crate::harness::memory::MemorySettings;
use crate::harness::prompts::{
    DEFAULT_PROMPT_TEMPLATE, PromptVariables, builtin_registry, compose,
};
use crate::harness::skills::SkillSettings;
use crate::harness::subagent::SubagentSettings;
use crate::harness::team::TeamSettings;
use crate::harness::terminal::{MAX_TERMINAL_SHELL_PATH_CHARS, TerminalShell};
use crate::harness::web::{WebSearchSettings, WebSearchSettingsError};

pub use crate::harness::web::{
    DEFAULT_WEB_SEARCH_MAX_RESULTS, DEFAULT_WEB_SEARCH_TIMEOUT_MS, MAX_WEB_SEARCH_RESULTS,
};

/// 未配置模型时使用的默认模型标识。
pub const DEFAULT_MODEL_ID: &str = "gpt-4o-mini";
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
/// 单批工具调用默认并发上限。
pub const DEFAULT_MAX_PARALLEL_TOOL_CALLS: usize = 4;
/// 单批工具调用允许的最大并发上限。
pub const MAX_PARALLEL_TOOL_CALLS: usize = 16;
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
/// 网页抓取允许的最大重定向次数。
pub const MAX_WEB_FETCH_REDIRECTS: u32 = 50;
/// 网页抓取 User-Agent 允许的最大字节数。
pub const MAX_WEB_FETCH_USER_AGENT_LENGTH: usize = 512;

/// Harness 运行时设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSettings {
    /// 请求 Provider 时使用的默认模型标识。
    pub default_model: String,
    /// 系统提示词模板标识（code/design/work/general）。
    pub prompt_template: String,
    /// 用户身份与偏好提示词，追加在模板正文之后。
    pub identity_prompt: String,
    /// 直接覆盖渲染结果的提示词（Agent 定义用）；为空表示按模板渲染。
    pub prompt_override: Option<String>,
    /// Agent 状态机与未来 Agent Profile 共享的预算设置。
    pub agent: AgentSettings,
    /// 单条命令超时时间，单位为毫秒。
    pub command_timeout_ms: u64,
    /// PTY 命令默认终端列数。
    pub command_pty_cols: u16,
    /// PTY 命令默认终端行数。
    pub command_pty_rows: u16,
    /// PTY 输出内存捕获上限（字节）。
    pub command_pty_max_capture_bytes: usize,
    /// 终端命令默认 shell。
    pub command_shell: TerminalShell,
    /// 终端 shell 可执行文件路径覆盖；为空时自动解析。
    pub command_shell_path: Option<String>,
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
    /// 是否启用 Prompt Cache 前缀策略与缓存 usage 统计。
    pub prompt_cache_enabled: bool,
    /// 是否在模型请求前调用 Provider 精确 token 计数。
    pub exact_token_counting: bool,
    /// 是否允许相邻只读工具调用并发执行。
    pub parallel_tool_calls: bool,
    /// 单批工具调用并发上限（1..=16）。
    pub max_parallel_tool_calls: usize,
    /// 后台任务输出环与并发上限。
    pub background: BackgroundSettings,
    /// 子代理开关、嵌套深度、并发、模型调用预算与等待上限。
    pub subagent: SubagentSettings,
    /// Cron 定时任务开关、上限、并发、TTL、轮询与补跑策略。
    pub cron: CronSettings,
    /// Agent Teams 开关、成员上限、单轮模型预算与消息长度上限。
    pub team: TeamSettings,
    /// Skill 技能开关与注入预算。
    pub skills: SkillSettings,
    /// 长期记忆开关、召回预算与写入约束。
    pub memory: MemorySettings,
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
    /// Web 搜索 provider 选择、预算与每 provider 端点/凭据配置。
    pub web_search: WebSearchSettings,
}

impl Default for HarnessSettings {
    fn default() -> Self {
        Self {
            default_model: DEFAULT_MODEL_ID.to_owned(),
            prompt_template: DEFAULT_PROMPT_TEMPLATE.to_owned(),
            identity_prompt: String::new(),
            prompt_override: None,
            agent: AgentSettings::default(),
            command_timeout_ms: DEFAULT_COMMAND_TIMEOUT_MS,
            command_pty_cols: DEFAULT_TERMINAL_COLS,
            command_pty_rows: DEFAULT_TERMINAL_ROWS,
            command_pty_max_capture_bytes: DEFAULT_PTY_CAPTURE_BYTES,
            command_shell: TerminalShell::Default,
            command_shell_path: None,
            max_file_read_bytes: DEFAULT_MAX_FILE_READ_BYTES,
            max_tool_output_chars: DEFAULT_MAX_TOOL_OUTPUT_CHARS,
            max_list_entries: DEFAULT_MAX_LIST_ENTRIES,
            auto_compact: true,
            context_window_tokens: DEFAULT_CONTEXT_WINDOW_TOKENS,
            reserve_tokens: DEFAULT_RESERVE_TOKENS,
            keep_recent_tokens: DEFAULT_KEEP_RECENT_TOKENS,
            max_compaction_input_chars: DEFAULT_MAX_COMPACTION_INPUT_CHARS,
            prompt_cache_enabled: true,
            exact_token_counting: false,
            parallel_tool_calls: true,
            max_parallel_tool_calls: DEFAULT_MAX_PARALLEL_TOOL_CALLS,
            background: BackgroundSettings::default(),
            subagent: SubagentSettings::default(),
            cron: CronSettings::default(),
            team: TeamSettings::default(),
            skills: SkillSettings::default(),
            memory: MemorySettings::default(),
            web_fetch_timeout_ms: DEFAULT_WEB_FETCH_TIMEOUT_MS,
            web_fetch_max_bytes: DEFAULT_WEB_FETCH_MAX_BYTES,
            web_fetch_max_chars: DEFAULT_WEB_FETCH_MAX_CHARS,
            web_fetch_max_redirects: DEFAULT_WEB_FETCH_MAX_REDIRECTS,
            web_fetch_user_agent: DEFAULT_WEB_FETCH_USER_AGENT.to_owned(),
            web_search: WebSearchSettings::default(),
        }
    }
}

impl HarnessSettings {
    /// 校验配置范围与组合约束。
    pub fn validate(&self) -> Result<(), HarnessSettingsError> {
        if self.default_model.trim().is_empty() {
            return Err(HarnessSettingsError::EmptyDefaultModel);
        }
        if self.prompt_template.trim().is_empty() {
            return Err(HarnessSettingsError::EmptyPromptTemplate);
        }
        self.agent.validate()?;
        if self.command_timeout_ms == 0 {
            return Err(HarnessSettingsError::ZeroCommandTimeout);
        }
        if self.command_pty_cols == 0 || self.command_pty_cols > MAX_TERMINAL_DIMENSION {
            return Err(HarnessSettingsError::InvalidCommandPtyDimension("cols"));
        }
        if self.command_pty_rows == 0 || self.command_pty_rows > MAX_TERMINAL_DIMENSION {
            return Err(HarnessSettingsError::InvalidCommandPtyDimension("rows"));
        }
        if self.command_pty_max_capture_bytes < MIN_PTY_CAPTURE_BYTES
            || self.command_pty_max_capture_bytes > MAX_PTY_CAPTURE_BYTES
        {
            return Err(HarnessSettingsError::InvalidCommandPtyCaptureLimit);
        }
        if let Some(path) = &self.command_shell_path {
            validate_command_shell_path(path)?;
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
        self.memory
            .validate()
            .map_err(HarnessSettingsError::Memory)?;
        if self.max_parallel_tool_calls == 0
            || self.max_parallel_tool_calls > MAX_PARALLEL_TOOL_CALLS
        {
            return Err(HarnessSettingsError::InvalidParallelToolCalls);
        }
        self.skills
            .validate()
            .map_err(HarnessSettingsError::Skills)?;
        self.background
            .validate()
            .map_err(HarnessSettingsError::Background)?;
        self.subagent
            .validate()
            .map_err(HarnessSettingsError::Subagent)?;
        self.cron.validate().map_err(HarnessSettingsError::Cron)?;
        self.team.validate().map_err(HarnessSettingsError::Team)?;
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
        self.web_search.validate()?;
        Ok(())
    }

    /// 返回扣除输出预留后的可用上下文 token 预算。
    pub fn effective_context_limit(&self) -> u64 {
        self.context_window_tokens
            .saturating_sub(self.reserve_tokens)
    }

    /// 渲染生效的系统提示词：显式覆盖优先，否则按 `prompt_template` 渲染并追加身份提示词。
    pub fn render_system_prompt(&self, workspace: &str) -> String {
        if let Some(prompt) = &self.prompt_override {
            return prompt.clone();
        }
        let registry = builtin_registry();
        let Some(template) = registry
            .get(&self.prompt_template)
            .or_else(|| registry.get(DEFAULT_PROMPT_TEMPLATE))
        else {
            return self.identity_prompt.clone();
        };
        let variables = PromptVariables {
            workspace: workspace.to_owned(),
            platform: PromptVariables::detect_platform().to_owned(),
            identity: self.identity_prompt.clone(),
            date: PromptVariables::today_utc(),
        };
        compose(template, &variables)
    }
}

fn validate_command_shell_path(path: &str) -> Result<(), HarnessSettingsError> {
    let trimmed = path.trim();
    let invalid = trimmed.is_empty()
        || trimmed.chars().count() > MAX_TERMINAL_SHELL_PATH_CHARS
        || trimmed.chars().any(char::is_control)
        || ((trimmed.contains('/') || trimmed.contains('\\'))
            && !std::path::Path::new(trimmed).is_absolute());
    if invalid {
        return Err(HarnessSettingsError::InvalidCommandShellPath);
    }
    Ok(())
}

/// HarnessSettings 校验失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarnessSettingsError {
    /// 默认模型标识为空。
    #[error("default_model 不能为空")]
    EmptyDefaultModel,
    /// 系统提示词模板标识为空。
    #[error("prompt_template 不能为空")]
    EmptyPromptTemplate,
    /// Agent 预算设置无效。
    #[error("Agent 预算设置无效：{0}")]
    Agent(#[from] AgentSettingsError),
    /// 命令超时未配置。
    #[error("command_timeout_ms 必须大于 0")]
    ZeroCommandTimeout,
    /// PTY 默认终端尺寸无效。
    #[error("command_pty_{0} 必须在 1..={MAX_TERMINAL_DIMENSION} 范围内")]
    InvalidCommandPtyDimension(&'static str),
    /// PTY 输出捕获上限无效。
    #[error(
        "command_pty_max_capture_bytes 必须在 {MIN_PTY_CAPTURE_BYTES}..={MAX_PTY_CAPTURE_BYTES} 字节范围内"
    )]
    InvalidCommandPtyCaptureLimit,
    /// 终端 shell 路径无效。
    #[error(
        "command_shell_path 不能为空、不能包含控制字符、长度不能超过 {MAX_TERMINAL_SHELL_PATH_CHARS}，且带目录时必须是绝对路径"
    )]
    InvalidCommandShellPath,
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
    WebSearch(#[from] WebSearchSettingsError),
    /// 记忆配置无效。
    #[error("记忆配置无效：{0}")]
    Memory(String),
    /// 工具并发上限无效。
    #[error("max_parallel_tool_calls 必须在 1..={MAX_PARALLEL_TOOL_CALLS} 范围内")]
    InvalidParallelToolCalls,
    /// 技能配置无效。
    #[error("技能配置无效：{0}")]
    Skills(String),
    /// 后台任务配置无效。
    #[error("后台任务配置无效：{0}")]
    Background(String),
    /// 子代理配置无效。
    #[error("子代理配置无效：{0}")]
    Subagent(String),
    /// Cron 定时任务配置无效。
    #[error("Cron 配置无效：{0}")]
    Cron(String),
    /// Agent Teams 配置无效。
    #[error("Agent Teams 配置无效：{0}")]
    Team(String),
}
