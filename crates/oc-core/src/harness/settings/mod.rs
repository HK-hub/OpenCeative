//! Harness 运行参数与默认值。
//!
//! 预算、超时、文件读取上限与输出截断阈值都属于可调配置，
//! 后续可由用户设置、项目设置或 Agent Profile 覆盖。
//!
//! - `constants`：默认值与上限常量；
//! - `error`：设置校验错误；
//! - `model`：`HarnessSettings` 结构、默认值与校验；
//! - `ports`：`SettingsProvider` 端口与静态快照实现；
//! - `live`：`LiveSettings`（`arc-swap` 原子快照）；
//! - `derived`：`TransformedSettings` 派生视图；
//! - `overrides`：`SettingsOverrides` 启动期覆盖。

mod constants;
mod derived;
mod error;
mod live;
mod model;
mod overrides;
mod ports;
mod validation;

pub use crate::harness::web::{
    DEFAULT_WEB_SEARCH_MAX_RESULTS, DEFAULT_WEB_SEARCH_TIMEOUT_MS, MAX_WEB_SEARCH_RESULTS,
};
pub use constants::{
    DEFAULT_COMMAND_TIMEOUT_MS, DEFAULT_CONTEXT_WINDOW_TOKENS, DEFAULT_KEEP_RECENT_TOKENS,
    DEFAULT_MAX_COMPACTION_INPUT_CHARS, DEFAULT_MAX_FILE_READ_BYTES, DEFAULT_MAX_LIST_ENTRIES,
    DEFAULT_MAX_PARALLEL_TOOL_CALLS, DEFAULT_MAX_TOOL_OUTPUT_CHARS, DEFAULT_MODEL_ID,
    DEFAULT_RESERVE_TOKENS, DEFAULT_STOP_HOOK_BLOCK_CAP, DEFAULT_TOOL_RESULT_KEEP_RECENT,
    DEFAULT_TOOL_RESULT_PRUNE_CHARS, DEFAULT_WEB_FETCH_MAX_BYTES, DEFAULT_WEB_FETCH_MAX_CHARS,
    DEFAULT_WEB_FETCH_MAX_REDIRECTS, DEFAULT_WEB_FETCH_TIMEOUT_MS, DEFAULT_WEB_FETCH_USER_AGENT,
    MAX_COMMAND_TIMEOUT_MS, MAX_COMPACTION_MODEL_CHARS, MAX_PARALLEL_TOOL_CALLS,
    MAX_STOP_HOOK_BLOCK_CAP, MAX_TOOL_RESULT_KEEP_RECENT, MAX_TOOL_RESULT_PRUNE_CHARS,
    MAX_WEB_FETCH_REDIRECTS, MAX_WEB_FETCH_USER_AGENT_LENGTH,
};
pub use derived::TransformedSettings;
pub use error::HarnessSettingsError;
pub use live::LiveSettings;
pub use model::HarnessSettings;
pub use overrides::SettingsOverrides;
pub use ports::SettingsProvider;
