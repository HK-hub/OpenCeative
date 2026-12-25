//! 数据库配置中心：类型化定义、作用域覆盖、校验、解析、审计与变更服务。
//!
//! Application 层只依赖 [`ConfigStore`]、[`ConfigValidator`] 与 [`ConfigResolver`]；
//! SQLite 仅作为 `ConfigStore` 的一个 Adapter。所有值以 JSON 存储，
//! 但写入前必须按定义类型与约束校验。

mod constants;
mod helpers;
mod ports;
mod resolver;
mod service;
mod types;
mod validator;

pub use constants::{
    DEFAULT_CONFIG_HISTORY_LIMIT, KEY_AGENT_MAX_MODEL_CALLS, KEY_EXECUTION_ENVIRONMENT,
    KEY_EXECUTION_SANDBOX_FILESYSTEM, KEY_HARNESS_AUTO_COMPACT, KEY_HARNESS_CONTEXT_WINDOW_TOKENS,
    KEY_HARNESS_DEFAULT_MODEL, KEY_HARNESS_KEEP_RECENT_TOKENS,
    KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS, KEY_HARNESS_RESERVE_TOKENS, KEY_HARNESS_SYSTEM_PROMPT,
    KEY_MCP_SERVERS, KEY_PROVIDER_ANTHROPIC_API_KEY, KEY_PROVIDER_ANTHROPIC_BASE_URL,
    KEY_PROVIDER_OPENAI_API_KEY, KEY_PROVIDER_OPENAI_BASE_URL, KEY_PROVIDER_PROTOCOL,
    KEY_TOOLS_COMMAND_TIMEOUT_MS, KEY_TOOLS_MAX_FILE_READ_BYTES, KEY_TOOLS_MAX_LIST_ENTRIES,
    KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, KEY_TOOLS_WEB_FETCH_MAX_BYTES, KEY_TOOLS_WEB_FETCH_MAX_CHARS,
    KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS,
    KEY_TOOLS_WEB_FETCH_USER_AGENT, KEY_TOOLS_WEB_SEARCH_API_KEY, KEY_TOOLS_WEB_SEARCH_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, KEY_TOOLS_WEB_SEARCH_PROVIDER,
    KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
};
pub use helpers::{clamp_history_limit, parse_user_config_value};
pub use ports::{ConfigFuture, ConfigResolver, ConfigStore, ConfigValidator};
pub use service::ConfigService;
pub use types::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigValueType, ConfigWrite, EffectiveScope, ResolvedConfig,
};
pub use validator::DefaultConfigValidator;
