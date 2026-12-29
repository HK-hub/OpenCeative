//! 运行时配置快照与解析错误。

use crate::config_system::ConfigError;
use crate::harness::mcp::McpServerConfig;
use crate::harness::provider::{
    ProviderProtocol, ProviderResilienceSettings, ProviderResilienceSettingsError,
};
use crate::harness::settings::{HarnessSettings, HarnessSettingsError};

/// 从数据库配置解析出的运行时配置快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// Harness 运行设置。
    pub settings: HarnessSettings,
    /// 模型协议适配器。
    pub provider_protocol: ProviderProtocol,
    /// OpenAI 兼容端点 base URL。
    pub openai_base_url: String,
    /// Anthropic 端点 base URL。
    pub anthropic_base_url: String,
    /// OpenAI API Key 的凭据引用；`None` 表示未配置。
    pub openai_credential_ref: Option<String>,
    /// Anthropic API Key 的凭据引用；`None` 表示未配置。
    pub anthropic_credential_ref: Option<String>,
    /// 是否启用 Provider 原生 Web Search。
    pub native_web_search: bool,
    /// OpenAI Responses Prompt Cache 保留策略。
    pub prompt_cache_retention: Option<String>,
    /// MCP 服务器配置列表（`mcp.servers`）。
    pub mcp_servers: Vec<McpServerConfig>,
    /// Provider 弹性配置（重试、限流、熔断）。
    pub provider_resilience: ProviderResilienceSettings,
}

/// 运行时配置解析错误。
#[derive(Debug, thiserror::Error)]
pub enum RuntimeConfigError {
    /// 配置中心读取失败。
    #[error("配置解析失败：{0}")]
    Config(#[from] ConfigError),
    /// 配置值类型或内容非法。
    #[error("配置值无效：{key}（{reason}）")]
    InvalidValue {
        /// 配置键。
        key: String,
        /// 失败原因。
        reason: String,
    },
    /// Harness 设置校验失败。
    #[error("Harness 设置无效：{0}")]
    Settings(#[from] HarnessSettingsError),
    /// Provider 弹性配置校验失败。
    #[error("Provider 弹性配置无效：{0}")]
    ProviderResilience(#[from] ProviderResilienceSettingsError),
}
