//! 运行时配置解析：把数据库配置中心有效值转换为 Harness 与 Provider 配置。
//!
//! CLI/GUI/SDK 在启动 Core 时调用 [`RuntimeConfig::resolve`]；解析失败显式
//! 报错，不静默回退到代码硬编码默认（默认值来自 `config_definitions`）。

use oc_agent::AgentSettings;
use serde_json::Value;

use crate::config_system::{
    ConfigError, ConfigResolver, EffectiveScope, KEY_AGENT_MAX_MODEL_CALLS,
    KEY_HARNESS_AUTO_COMPACT, KEY_HARNESS_CONTEXT_WINDOW_TOKENS, KEY_HARNESS_DEFAULT_MODEL,
    KEY_HARNESS_KEEP_RECENT_TOKENS, KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS,
    KEY_HARNESS_RESERVE_TOKENS, KEY_HARNESS_SYSTEM_PROMPT, KEY_MCP_SERVERS,
    KEY_PROVIDER_ANTHROPIC_API_KEY, KEY_PROVIDER_ANTHROPIC_BASE_URL, KEY_PROVIDER_OPENAI_API_KEY,
    KEY_PROVIDER_OPENAI_BASE_URL, KEY_PROVIDER_PROTOCOL, KEY_TOOLS_COMMAND_TIMEOUT_MS,
    KEY_TOOLS_MAX_FILE_READ_BYTES, KEY_TOOLS_MAX_LIST_ENTRIES, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS,
};
use crate::harness::mcp::McpServerConfig;
use crate::harness::provider::ProviderProtocol;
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
    /// MCP 服务器配置列表（`mcp.servers`）。
    pub mcp_servers: Vec<McpServerConfig>,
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
}

impl RuntimeConfig {
    /// 按有效作用域解析全部运行时配置。
    pub async fn resolve(
        resolver: &dyn ConfigResolver,
        scope: &EffectiveScope,
    ) -> Result<Self, RuntimeConfigError> {
        let default_model = string_value(resolver, KEY_HARNESS_DEFAULT_MODEL, scope).await?;
        let system_prompt = string_value(resolver, KEY_HARNESS_SYSTEM_PROMPT, scope).await?;
        let max_model_calls = u64_value(resolver, KEY_AGENT_MAX_MODEL_CALLS, scope).await?;
        let max_model_calls = u32::try_from(max_model_calls)
            .map_err(|_| invalid_value(KEY_AGENT_MAX_MODEL_CALLS, "超出 u32 可表示范围"))?;
        let command_timeout_ms = u64_value(resolver, KEY_TOOLS_COMMAND_TIMEOUT_MS, scope).await?;
        let max_file_read_bytes =
            usize_value(resolver, KEY_TOOLS_MAX_FILE_READ_BYTES, scope).await?;
        let max_tool_output_chars =
            usize_value(resolver, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, scope).await?;
        let max_list_entries = usize_value(resolver, KEY_TOOLS_MAX_LIST_ENTRIES, scope).await?;
        let auto_compact = bool_value(resolver, KEY_HARNESS_AUTO_COMPACT, scope).await?;
        let context_window_tokens =
            u64_value(resolver, KEY_HARNESS_CONTEXT_WINDOW_TOKENS, scope).await?;
        let reserve_tokens = u64_value(resolver, KEY_HARNESS_RESERVE_TOKENS, scope).await?;
        let keep_recent_tokens = u64_value(resolver, KEY_HARNESS_KEEP_RECENT_TOKENS, scope).await?;
        let max_compaction_input_chars =
            usize_value(resolver, KEY_HARNESS_MAX_COMPACTION_INPUT_CHARS, scope).await?;

        let settings = HarnessSettings {
            default_model,
            system_prompt,
            agent: AgentSettings { max_model_calls },
            command_timeout_ms,
            max_file_read_bytes,
            max_tool_output_chars,
            max_list_entries,
            auto_compact,
            context_window_tokens,
            reserve_tokens,
            keep_recent_tokens,
            max_compaction_input_chars,
        };
        settings.validate()?;

        let protocol_raw = string_value(resolver, KEY_PROVIDER_PROTOCOL, scope).await?;
        let provider_protocol = ProviderProtocol::parse(&protocol_raw).ok_or_else(|| {
            invalid_value(
                KEY_PROVIDER_PROTOCOL,
                format!("不支持的协议：{protocol_raw}"),
            )
        })?;
        let openai_base_url = string_value(resolver, KEY_PROVIDER_OPENAI_BASE_URL, scope).await?;
        let anthropic_base_url =
            string_value(resolver, KEY_PROVIDER_ANTHROPIC_BASE_URL, scope).await?;
        let openai_credential_ref =
            optional_string(resolver, KEY_PROVIDER_OPENAI_API_KEY, scope).await?;
        let anthropic_credential_ref =
            optional_string(resolver, KEY_PROVIDER_ANTHROPIC_API_KEY, scope).await?;
        let mcp_value = resolve_value(resolver, KEY_MCP_SERVERS, scope).await?;
        let mcp_servers: Vec<McpServerConfig> =
            serde_json::from_value(mcp_value).map_err(|error| {
                invalid_value(KEY_MCP_SERVERS, format!("解析 MCP 服务器配置失败：{error}"))
            })?;
        for server in &mcp_servers {
            server
                .validate()
                .map_err(|error| invalid_value(KEY_MCP_SERVERS, error.to_string()))?;
        }

        Ok(Self {
            settings,
            provider_protocol,
            openai_base_url,
            anthropic_base_url,
            openai_credential_ref,
            anthropic_credential_ref,
            mcp_servers,
        })
    }
}

async fn resolve_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<Value, RuntimeConfigError> {
    let resolved = resolver.resolve(key, scope).await?;
    Ok(resolved.value)
}

async fn string_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<String, RuntimeConfigError> {
    let value = resolve_value(resolver, key, scope).await?;
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid_value(key, "期望字符串"))
}

async fn optional_string(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<Option<String>, RuntimeConfigError> {
    let value = string_value(resolver, key, scope).await?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_owned()))
    }
}

async fn u64_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<u64, RuntimeConfigError> {
    let value = resolve_value(resolver, key, scope).await?;
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|number| u64::try_from(number).ok()))
        .ok_or_else(|| invalid_value(key, "期望非负整数"))
}

async fn usize_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<usize, RuntimeConfigError> {
    let value = u64_value(resolver, key, scope).await?;
    usize::try_from(value).map_err(|_| invalid_value(key, "超出 usize 可表示范围"))
}

async fn bool_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<bool, RuntimeConfigError> {
    let value = resolve_value(resolver, key, scope).await?;
    value
        .as_bool()
        .ok_or_else(|| invalid_value(key, "期望布尔值"))
}

fn invalid_value(key: &str, reason: impl Into<String>) -> RuntimeConfigError {
    RuntimeConfigError::InvalidValue {
        key: key.to_owned(),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::RuntimeConfig;
    use crate::Store;
    use crate::config_system::{
        ConfigResolver, ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator,
        EffectiveScope, KEY_HARNESS_AUTO_COMPACT, KEY_HARNESS_DEFAULT_MODEL,
        KEY_PROVIDER_ANTHROPIC_API_KEY, KEY_PROVIDER_OPENAI_API_KEY, KEY_PROVIDER_PROTOCOL,
    };
    use crate::harness::provider::ProviderProtocol;
    use crate::harness::settings::HarnessSettings;

    fn service(store: &Store) -> ConfigService {
        ConfigService::new(Arc::new(store.clone()), Arc::new(DefaultConfigValidator))
    }

    #[tokio::test]
    async fn runtime_config_resolves_seeded_defaults_and_overrides() {
        let store = Store::open_in_memory().await.expect("内存库");
        let config = service(&store);
        let defaults = RuntimeConfig::resolve(&config, &EffectiveScope::default())
            .await
            .expect("默认配置可解析");
        assert_eq!(defaults.settings, HarnessSettings::default());
        assert_eq!(defaults.provider_protocol, ProviderProtocol::OpenAiChat);
        assert_eq!(defaults.openai_credential_ref, None);
        assert!(defaults.mcp_servers.is_empty());

        config
            .set(ConfigWrite {
                config_key: KEY_HARNESS_DEFAULT_MODEL.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value: json!("claude-sonnet-4-5"),
                expected_version: None,
                actor: "test".to_owned(),
                reason: None,
            })
            .await
            .expect("写入模型覆盖");
        config
            .set(ConfigWrite {
                config_key: KEY_PROVIDER_PROTOCOL.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value: json!("anthropic_messages"),
                expected_version: None,
                actor: "test".to_owned(),
                reason: None,
            })
            .await
            .expect("写入协议覆盖");
        let overridden = RuntimeConfig::resolve(&config, &EffectiveScope::default())
            .await
            .expect("覆盖后可解析");
        assert_eq!(overridden.settings.default_model, "claude-sonnet-4-5");
        assert_eq!(
            overridden.provider_protocol,
            ProviderProtocol::AnthropicMessages
        );
        assert!(overridden.settings.auto_compact);
        assert_eq!(
            overridden.settings.context_window_tokens,
            HarnessSettings::default().context_window_tokens
        );
    }

    #[tokio::test]
    async fn runtime_config_rejects_wrong_value_type() {
        use crate::config_system::{
            ConfigDefinition, ConfigError, ConfigFuture, ConfigValueType, ResolvedConfig,
        };

        struct TypedResolver;

        impl ConfigResolver for TypedResolver {
            fn resolve(
                &self,
                config_key: &str,
                _scope: &EffectiveScope,
            ) -> ConfigFuture<'_, Result<ResolvedConfig, ConfigError>> {
                let key = config_key.to_owned();
                Box::pin(async move {
                    let (value_type, default_value, value) = match key.as_str() {
                        KEY_HARNESS_DEFAULT_MODEL => {
                            (ConfigValueType::Integer, json!(1), json!(123))
                        }
                        KEY_HARNESS_AUTO_COMPACT => {
                            (ConfigValueType::Boolean, json!(true), json!(true))
                        }
                        KEY_PROVIDER_PROTOCOL => (
                            ConfigValueType::Enum,
                            json!("openai_chat"),
                            json!(ProviderProtocol::OpenAiChat.as_str()),
                        ),
                        KEY_PROVIDER_ANTHROPIC_API_KEY | KEY_PROVIDER_OPENAI_API_KEY => {
                            (ConfigValueType::String, json!(""), json!(""))
                        }
                        _ if key.starts_with("harness.") || key.starts_with("tools.") => {
                            (ConfigValueType::Integer, json!(100), json!(100))
                        }
                        _ => (ConfigValueType::String, json!(""), json!("")),
                    };
                    Ok(ResolvedConfig {
                        definition: ConfigDefinition {
                            config_key: key,
                            category: "test".to_owned(),
                            tags: Vec::new(),
                            value_type,
                            default_value,
                            description: String::new(),
                            constraints: json!({}),
                            is_secret_ref: false,
                            is_editable: true,
                            created_at_ms: 0,
                            updated_at_ms: 0,
                        },
                        value,
                        source_scope_type: None,
                        source_scope_id: None,
                        source_version: None,
                    })
                })
            }
        }

        let error = RuntimeConfig::resolve(&TypedResolver, &EffectiveScope::default())
            .await
            .expect_err("错误类型必须显式报错");
        assert!(matches!(
            error,
            super::RuntimeConfigError::InvalidValue { .. }
        ));
    }
}
