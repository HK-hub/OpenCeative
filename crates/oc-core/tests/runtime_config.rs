//! 运行时配置解析测试：种子默认值、覆盖与类型错误。

use std::sync::Arc;

use oc_core::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigFuture, ConfigResolver, ConfigScopeType,
    ConfigService, ConfigValueType, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_CRON_CATCH_UP, KEY_CRON_ENABLED, KEY_CRON_MAX_AGE_DAYS, KEY_CRON_MAX_CONCURRENT,
    KEY_CRON_MAX_SCHEDULES, KEY_CRON_POLL_INTERVAL_MS, KEY_HARNESS_AUTO_COMPACT,
    KEY_HARNESS_DEFAULT_MODEL, KEY_HARNESS_EXACT_TOKEN_COUNTING, KEY_HARNESS_PROMPT_CACHE_ENABLED,
    KEY_HARNESS_STOP_HOOK_BLOCK_CAP, KEY_MCP_AUTO_REFRESH, KEY_MCP_MAX_LIST_PAGES,
    KEY_MCP_RESOURCE_MAX_BYTES, KEY_PROVIDER_ANTHROPIC_API_KEY,
    KEY_PROVIDER_CIRCUIT_BREAKER_ENABLED, KEY_PROVIDER_CIRCUIT_BREAKER_FAILURE_THRESHOLD,
    KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_MAX_CALLS,
    KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_SUCCESS_THRESHOLD,
    KEY_PROVIDER_CIRCUIT_BREAKER_OPEN_DURATION_MS, KEY_PROVIDER_OPENAI_API_KEY,
    KEY_PROVIDER_PROTOCOL, KEY_PROVIDER_RATE_LIMIT_BURST_SIZE, KEY_PROVIDER_RATE_LIMIT_DIMENSIONS,
    KEY_PROVIDER_RATE_LIMIT_ENABLED, KEY_PROVIDER_RATE_LIMIT_MAX_REQUESTS_PER_SECOND,
    KEY_PROVIDER_RATE_LIMIT_MAX_WAIT_MS, KEY_PROVIDER_RETRY_BASE_DELAY_MS,
    KEY_PROVIDER_RETRY_MAX_ATTEMPTS, KEY_PROVIDER_RETRY_MAX_DELAY_MS, KEY_TEAM_AUTO_CLAIM_TASKS,
    KEY_TEAM_ENABLED, KEY_TEAM_IDLE_POLL_MS, KEY_TEAM_MAX_MEMBERS, KEY_TEAM_MAX_MESSAGE_CHARS,
    KEY_TEAM_MAX_MODEL_CALLS, KEY_TEAM_PERMISSION_BUBBLING, KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS,
    KEY_TEAM_SHUTDOWN_GRACE_MS, KEY_TOOLS_COMMAND_SHELL, KEY_TOOLS_COMMAND_SHELL_PATH,
    KEY_WORKTREE_ENABLED, ResolvedConfig,
};
use oc_core::harness::provider::{
    ProviderProtocol, ProviderResilienceSettings, RateLimitDimension,
};
use oc_core::harness::settings::HarnessSettings;
use oc_core::{Repositories, RuntimeConfig, RuntimeConfigError, SqliteDatabase};
use serde_json::json;

fn service(repositories: &Repositories) -> ConfigService {
    ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    )
}

#[tokio::test]
async fn runtime_config_resolves_seeded_defaults_and_overrides() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let config = service(&repositories);
    let defaults = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置可解析");
    assert_eq!(defaults.settings, HarnessSettings::default());
    assert_eq!(defaults.settings.stop_hook_block_cap, 8);
    assert_eq!(defaults.provider_protocol, ProviderProtocol::OpenAiChat);
    assert_eq!(defaults.openai_credential_ref, None);
    assert!(defaults.mcp_servers.is_empty());
    assert_eq!(
        defaults.provider_resilience,
        ProviderResilienceSettings::default()
    );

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
    config
        .set(ConfigWrite {
            config_key: KEY_HARNESS_PROMPT_CACHE_ENABLED.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(false),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入 Prompt Cache 覆盖");
    config
        .set(ConfigWrite {
            config_key: KEY_HARNESS_STOP_HOOK_BLOCK_CAP.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(3),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入 Stop Hook 上限覆盖");
    let overridden = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖后可解析");
    assert_eq!(overridden.settings.default_model, "claude-sonnet-4-5");
    assert_eq!(
        overridden.provider_protocol,
        ProviderProtocol::AnthropicMessages
    );
    assert!(overridden.settings.auto_compact);
    assert!(!overridden.settings.prompt_cache_enabled);
    assert_eq!(overridden.settings.stop_hook_block_cap, 3);
    assert_eq!(
        overridden.settings.context_window_tokens,
        HarnessSettings::default().context_window_tokens
    );
    assert_eq!(
        overridden.provider_resilience.rate_limit.dimensions,
        vec![
            RateLimitDimension::Global,
            RateLimitDimension::Provider,
            RateLimitDimension::Model,
            RateLimitDimension::Credential,
        ]
    );
}

#[tokio::test]
async fn runtime_config_resolves_cron_settings_and_overrides() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let config = service(&repositories);
    let definitions = config
        .list_definitions(ConfigFilter::default())
        .await
        .expect("列出定义");
    for key in [
        KEY_CRON_ENABLED,
        KEY_CRON_MAX_SCHEDULES,
        KEY_CRON_MAX_CONCURRENT,
        KEY_CRON_MAX_AGE_DAYS,
        KEY_CRON_POLL_INTERVAL_MS,
        KEY_CRON_CATCH_UP,
    ] {
        assert!(
            definitions
                .iter()
                .any(|definition| definition.config_key == key),
            "缺少 Cron 配置定义 {key}"
        );
    }
    for (key, value) in [
        (KEY_CRON_ENABLED, json!(false)),
        (KEY_CRON_CATCH_UP, json!(false)),
        (KEY_CRON_MAX_AGE_DAYS, json!(7)),
        (KEY_CRON_POLL_INTERVAL_MS, json!(5_000)),
        (KEY_CRON_MAX_SCHEDULES, json!(10)),
        (KEY_CRON_MAX_CONCURRENT, json!(4)),
    ] {
        config
            .set(ConfigWrite {
                config_key: key.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: "test".to_owned(),
                reason: None,
            })
            .await
            .unwrap_or_else(|error| panic!("写入 {key} 失败：{error}"));
    }
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("解析 Cron 覆盖");
    assert!(!runtime.settings.cron.enabled);
    assert!(!runtime.settings.cron.catch_up);
    assert_eq!(runtime.settings.cron.max_age_days, 7);
    assert_eq!(runtime.settings.cron.poll_interval_ms, 5_000);
    assert_eq!(runtime.settings.cron.max_schedules, 10);
    assert_eq!(runtime.settings.cron.max_concurrent, 4);
}

#[tokio::test]
async fn runtime_config_resolves_team_settings_and_overrides() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let config = service(&repositories);
    let definitions = config
        .list_definitions(ConfigFilter::default())
        .await
        .expect("列出定义");
    for key in [
        KEY_TEAM_ENABLED,
        KEY_TEAM_MAX_MEMBERS,
        KEY_TEAM_MAX_MODEL_CALLS,
        KEY_TEAM_MAX_MESSAGE_CHARS,
        KEY_TEAM_PERMISSION_BUBBLING,
        KEY_TEAM_SHUTDOWN_GRACE_MS,
        KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS,
        KEY_TEAM_AUTO_CLAIM_TASKS,
        KEY_TEAM_IDLE_POLL_MS,
    ] {
        assert!(
            definitions
                .iter()
                .any(|definition| definition.config_key == key),
            "缺少团队配置定义 {key}"
        );
    }
    for (key, value) in [
        (KEY_TEAM_ENABLED, json!(false)),
        (KEY_TEAM_MAX_MEMBERS, json!(4)),
        (KEY_TEAM_MAX_MODEL_CALLS, json!(8)),
        (KEY_TEAM_MAX_MESSAGE_CHARS, json!(4_000)),
        (KEY_TEAM_PERMISSION_BUBBLING, json!(false)),
        (KEY_TEAM_SHUTDOWN_GRACE_MS, json!(5_000)),
        (KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS, json!(20_000)),
        (KEY_TEAM_AUTO_CLAIM_TASKS, json!(false)),
        (KEY_TEAM_IDLE_POLL_MS, json!(1_000)),
    ] {
        config
            .set(ConfigWrite {
                config_key: key.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: "test".to_owned(),
                reason: None,
            })
            .await
            .unwrap_or_else(|error| panic!("写入 {key} 失败：{error}"));
    }
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("解析团队覆盖");
    assert!(!runtime.settings.team.enabled);
    assert_eq!(runtime.settings.team.max_members, 4);
    assert_eq!(runtime.settings.team.max_model_calls, 8);
    assert_eq!(runtime.settings.team.max_message_chars, 4_000);
    assert!(!runtime.settings.team.permission_bubbling);
    assert_eq!(runtime.settings.team.shutdown_grace_ms, 5_000);
    assert_eq!(runtime.settings.team.plan_approval_timeout_ms, 20_000);
    assert!(!runtime.settings.team.auto_claim_tasks);
    assert_eq!(runtime.settings.team.idle_poll_ms, 1_000);
}

#[tokio::test]
async fn runtime_config_resolves_worktree_enabled() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let config = service(&repositories);
    let definitions = config
        .list_definitions(ConfigFilter::default())
        .await
        .expect("列出定义");
    assert!(
        definitions
            .iter()
            .any(|definition| definition.config_key == KEY_WORKTREE_ENABLED),
        "缺少 worktree 配置定义"
    );
    let defaults = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置");
    assert!(defaults.settings.worktree.enabled);
    config
        .set(ConfigWrite {
            config_key: KEY_WORKTREE_ENABLED.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(false),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入 worktree 覆盖");
    let overridden = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖后配置");
    assert!(!overridden.settings.worktree.enabled);
}

#[tokio::test]
async fn runtime_config_resolves_mcp_settings_and_overrides() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let config = service(&repositories);
    let definitions = config
        .list_definitions(ConfigFilter::default())
        .await
        .expect("列出定义");
    for key in [
        KEY_MCP_AUTO_REFRESH,
        KEY_MCP_MAX_LIST_PAGES,
        KEY_MCP_RESOURCE_MAX_BYTES,
    ] {
        assert!(
            definitions
                .iter()
                .any(|definition| definition.config_key == key),
            "缺少 MCP 配置定义：{key}"
        );
    }
    let defaults = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置");
    assert!(defaults.settings.mcp.auto_refresh);
    assert_eq!(defaults.settings.mcp.max_list_pages, 50);
    assert_eq!(defaults.settings.mcp.resource_max_bytes, 1_048_576);

    for (key, value) in [
        (KEY_MCP_AUTO_REFRESH, json!(false)),
        (KEY_MCP_MAX_LIST_PAGES, json!(10)),
        (KEY_MCP_RESOURCE_MAX_BYTES, json!(4_096)),
    ] {
        config
            .set(ConfigWrite {
                config_key: key.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: "test".to_owned(),
                reason: None,
            })
            .await
            .expect("写入 MCP 覆盖");
    }
    let overridden = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖后配置");
    assert!(!overridden.settings.mcp.auto_refresh);
    assert_eq!(overridden.settings.mcp.max_list_pages, 10);
    assert_eq!(overridden.settings.mcp.resource_max_bytes, 4_096);
}

#[tokio::test]
async fn runtime_config_validates_cross_field_provider_resilience() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let config = service(&repositories);
    config
        .set(ConfigWrite {
            config_key: KEY_PROVIDER_RETRY_BASE_DELAY_MS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(10_000),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入基础延迟");
    config
        .set(ConfigWrite {
            config_key: KEY_PROVIDER_RETRY_MAX_DELAY_MS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(5_000),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入最大延迟");
    let error = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect_err("base_delay 大于 max_delay 必须报错");
    assert!(matches!(error, RuntimeConfigError::ProviderResilience(_)));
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
                KEY_HARNESS_PROMPT_CACHE_ENABLED => {
                    (ConfigValueType::Boolean, json!(true), json!(true))
                }
                KEY_HARNESS_EXACT_TOKEN_COUNTING => {
                    (ConfigValueType::Boolean, json!(false), json!(false))
                }
                KEY_PROVIDER_PROTOCOL => (
                    ConfigValueType::Enum,
                    json!("openai_chat"),
                    json!(ProviderProtocol::OpenAiChat.as_str()),
                ),
                KEY_PROVIDER_ANTHROPIC_API_KEY | KEY_PROVIDER_OPENAI_API_KEY => {
                    (ConfigValueType::String, json!(""), json!(""))
                }
                KEY_PROVIDER_RATE_LIMIT_ENABLED | KEY_PROVIDER_CIRCUIT_BREAKER_ENABLED => {
                    (ConfigValueType::Boolean, json!(true), json!(true))
                }
                KEY_PROVIDER_RATE_LIMIT_DIMENSIONS => (
                    ConfigValueType::StringList,
                    json!(["global"]),
                    json!(["global"]),
                ),
                KEY_PROVIDER_RETRY_MAX_ATTEMPTS
                | KEY_PROVIDER_RETRY_BASE_DELAY_MS
                | KEY_PROVIDER_RETRY_MAX_DELAY_MS
                | KEY_PROVIDER_RATE_LIMIT_MAX_REQUESTS_PER_SECOND
                | KEY_PROVIDER_RATE_LIMIT_BURST_SIZE
                | KEY_PROVIDER_RATE_LIMIT_MAX_WAIT_MS
                | KEY_PROVIDER_CIRCUIT_BREAKER_FAILURE_THRESHOLD
                | KEY_PROVIDER_CIRCUIT_BREAKER_OPEN_DURATION_MS
                | KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_MAX_CALLS
                | KEY_PROVIDER_CIRCUIT_BREAKER_HALF_OPEN_SUCCESS_THRESHOLD => {
                    (ConfigValueType::Integer, json!(10), json!(10))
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
