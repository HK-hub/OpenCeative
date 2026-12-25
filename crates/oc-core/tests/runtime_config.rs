//! 运行时配置解析测试：种子默认值、覆盖与类型错误。

use std::sync::Arc;

use oc_core::config_system::{
    ConfigDefinition, ConfigError, ConfigFuture, ConfigResolver, ConfigScopeType, ConfigService,
    ConfigValueType, ConfigWrite, DefaultConfigValidator, EffectiveScope, KEY_HARNESS_AUTO_COMPACT,
    KEY_HARNESS_DEFAULT_MODEL, KEY_PROVIDER_ANTHROPIC_API_KEY, KEY_PROVIDER_OPENAI_API_KEY,
    KEY_PROVIDER_PROTOCOL, KEY_TOOLS_COMMAND_SHELL, KEY_TOOLS_COMMAND_SHELL_PATH, ResolvedConfig,
};
use oc_core::harness::provider::ProviderProtocol;
use oc_core::harness::settings::HarnessSettings;
use oc_core::{RuntimeConfig, RuntimeConfigError, Store};
use serde_json::json;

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
                KEY_HARNESS_DEFAULT_MODEL => (ConfigValueType::Integer, json!(1), json!(123)),
                KEY_HARNESS_AUTO_COMPACT => (ConfigValueType::Boolean, json!(true), json!(true)),
                KEY_PROVIDER_PROTOCOL => (
                    ConfigValueType::Enum,
                    json!("openai_chat"),
                    json!(ProviderProtocol::OpenAiChat.as_str()),
                ),
                KEY_PROVIDER_ANTHROPIC_API_KEY | KEY_PROVIDER_OPENAI_API_KEY => {
                    (ConfigValueType::String, json!(""), json!(""))
                }
                KEY_TOOLS_COMMAND_SHELL => {
                    (ConfigValueType::Enum, json!("default"), json!("default"))
                }
                KEY_TOOLS_COMMAND_SHELL_PATH => (ConfigValueType::Path, json!(""), json!("")),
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

#[tokio::test]
async fn runtime_config_rejects_wrong_value_type() {
    let error = RuntimeConfig::resolve(&TypedResolver, &EffectiveScope::default())
        .await
        .expect_err("错误类型必须显式报错");
    assert!(matches!(error, RuntimeConfigError::InvalidValue { .. }));
}
