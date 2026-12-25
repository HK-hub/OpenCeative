//! 单一基线配置与运行时解析测试：baseline 种子、provider/auto 覆盖与旧库拒绝。

mod common;

use std::sync::Arc;

use common::temp_root;
use oc_core::config_system::{
    ConfigError, ConfigFilter, ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator,
    EffectiveScope, KEY_TOOLS_WEB_SEARCH_AUTO_ORDER, KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY,
    KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY, KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, KEY_TOOLS_WEB_SEARCH_PROVIDER,
    KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY, KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
};
use oc_core::harness::settings::{
    HarnessSettings, MAX_WEB_FETCH_REDIRECTS, MAX_WEB_FETCH_USER_AGENT_LENGTH,
};
use oc_core::harness::web::{
    WebSearchAutoSettings, WebSearchAutoStrategy, WebSearchProviderId, WebSearchProviderSettings,
    WebSearchSelection, WebSearchSettings,
};
use oc_core::{RuntimeConfig, Store, StoreError};
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};

fn service(store: &Store) -> ConfigService {
    ConfigService::new(Arc::new(store.clone()), Arc::new(DefaultConfigValidator))
}

fn write(key: &str, value: Value) -> ConfigWrite {
    ConfigWrite {
        config_key: key.to_owned(),
        scope_type: ConfigScopeType::User,
        scope_id: String::new(),
        value,
        expected_version: None,
        actor: "test".to_owned(),
        reason: None,
    }
}

#[tokio::test]
async fn seeded_web_search_config_defaults_enable_duckduckgo() {
    let store = Store::open_in_memory().await.expect("内存库");
    let config = service(&store);
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置可解析");
    let search = &runtime.settings.web_search;
    assert_eq!(
        search.provider,
        WebSearchSelection::Provider(WebSearchProviderId::DuckDuckGo)
    );
    assert_eq!(
        search
            .settings_for(WebSearchProviderId::DuckDuckGo)
            .base_url,
        WebSearchProviderId::DuckDuckGo.default_endpoint()
    );
    assert!(search.duckduckgo.credential_ref.is_none());
    assert_eq!(search.auto.strategy, WebSearchAutoStrategy::Ordered);
    assert_eq!(search.auto.order, WebSearchProviderId::ALL.to_vec());
    assert_provider_metadata(&config).await;
}

async fn assert_provider_metadata(config: &ConfigService) {
    for id in WebSearchProviderId::ALL {
        assert!(
            id.requires_credential() == id.credential_env().is_some(),
            "{id} 凭据元数据必须一致"
        );
    }
    let definition = config
        .get_definition(KEY_TOOLS_WEB_SEARCH_PROVIDER)
        .await
        .expect("provider 定义存在");
    assert_eq!(definition.default_value, json!("duckduckgo"));
    let allowed = definition
        .constraints
        .get("allowed_values")
        .and_then(Value::as_array)
        .expect("provider 枚举约束");
    let mut expected = vec![json!("auto")];
    expected.extend(WebSearchProviderId::ALL.iter().map(|id| json!(id.as_str())));
    assert_eq!(allowed, &expected);

    let search_defs = config
        .list_definitions(ConfigFilter {
            category: Some("tools".to_owned()),
            tag: Some("search".to_owned()),
        })
        .await
        .expect("按标签查询搜索配置");
    for key in [
        KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY,
        KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY,
        KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY,
        KEY_TOOLS_WEB_SEARCH_AUTO_ORDER,
    ] {
        assert!(
            search_defs.iter().any(|item| item.config_key == key),
            "缺少配置定义 {key}"
        );
    }
    for legacy_key in ["tools.web_search.base_url", "tools.web_search.api_key"] {
        let error = config
            .get_definition(legacy_key)
            .await
            .expect_err("开发期单一基线不应保留旧键");
        assert!(matches!(error, ConfigError::DefinitionNotFound(_)));
    }
}

#[tokio::test]
async fn runtime_config_resolves_selected_provider_settings() {
    let store = Store::open_in_memory().await.expect("内存库");
    let config = service(&store);
    for (key, value) in [
        (KEY_TOOLS_WEB_SEARCH_PROVIDER, json!("tavily")),
        (
            KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY,
            json!("credential:env/CUSTOM_TAVILY_KEY"),
        ),
        (
            KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL,
            json!("https://search.gateway.example/tavily"),
        ),
        (KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS, json!(12_000)),
        (KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, json!(3)),
    ] {
        config.set(write(key, value)).await.expect("写入覆盖");
    }
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖后可解析");
    let search = &runtime.settings.web_search;
    assert_eq!(
        search.provider,
        WebSearchSelection::Provider(WebSearchProviderId::Tavily)
    );
    assert_eq!(search.timeout_ms, 12_000);
    assert_eq!(search.max_results, 3);
    assert_eq!(
        search.settings_for(WebSearchProviderId::Tavily).base_url,
        "https://search.gateway.example/tavily"
    );
    assert_eq!(
        search
            .settings_for(WebSearchProviderId::Tavily)
            .credential_ref
            .as_deref(),
        Some("credential:env/CUSTOM_TAVILY_KEY")
    );

    let error = config
        .set(write(KEY_TOOLS_WEB_SEARCH_PROVIDER, json!("bing")))
        .await
        .expect_err("未知 provider 必须被拒绝");
    assert!(matches!(error, ConfigError::InvalidValue(_)));
}

#[tokio::test]
async fn runtime_config_resolves_auto_selection_settings() {
    let store = Store::open_in_memory().await.expect("内存库");
    let config = service(&store);
    for (key, value) in [
        (KEY_TOOLS_WEB_SEARCH_PROVIDER, json!("auto")),
        (KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY, json!("random")),
        (
            KEY_TOOLS_WEB_SEARCH_AUTO_ORDER,
            json!(["tavily", "brave", "duckduckgo"]),
        ),
        (
            KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY,
            json!("credential:env/CUSTOM_TAVILY_KEY"),
        ),
    ] {
        config.set(write(key, value)).await.expect("写入 auto 覆盖");
    }
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("auto 配置可解析");
    let search = &runtime.settings.web_search;
    assert_eq!(search.provider, WebSearchSelection::Auto);
    assert_eq!(search.auto.strategy, WebSearchAutoStrategy::Random);
    assert_eq!(
        search.auto.order,
        vec![
            WebSearchProviderId::Tavily,
            WebSearchProviderId::Brave,
            WebSearchProviderId::DuckDuckGo
        ]
    );
    assert_eq!(
        search
            .settings_for(WebSearchProviderId::Tavily)
            .credential_ref
            .as_deref(),
        Some("credential:env/CUSTOM_TAVILY_KEY")
    );
    let error = config
        .set(write(KEY_TOOLS_WEB_SEARCH_AUTO_STRATEGY, json!("invalid")))
        .await
        .expect_err("未知 auto 策略必须被拒绝");
    assert!(matches!(error, ConfigError::InvalidValue(_)));
}

#[tokio::test]
async fn incompatible_multi_version_database_is_rejected() {
    let root = temp_root("opencreative-baseline-guard");
    let database = root.join("core.db");
    {
        let store = Store::open(&database).await.expect("首次打开基线库");
        store
            .database()
            .connection()
            .execute_unprepared(
                "INSERT INTO schema_migrations (version, applied_at_ms) VALUES (2, 1)",
            )
            .await
            .expect("写入旧多版本标记");
    }
    let error = match Store::open(&database).await {
        Ok(_) => panic!("旧多版本数据库必须被拒绝"),
        Err(error) => error,
    };
    assert!(matches!(error, StoreError::InvalidData(_)));
    assert!(error.to_string().contains("单一基线"));
}

#[test]
fn web_settings_validate_fetch_bounds() {
    let redirects = HarnessSettings {
        web_fetch_max_redirects: MAX_WEB_FETCH_REDIRECTS + 1,
        ..HarnessSettings::default()
    };
    assert!(redirects.validate().is_err());
    let user_agent = HarnessSettings {
        web_fetch_user_agent: "a".repeat(MAX_WEB_FETCH_USER_AGENT_LENGTH + 1),
        ..HarnessSettings::default()
    };
    assert!(user_agent.validate().is_err());
    let header_injection = HarnessSettings {
        web_fetch_user_agent: "Agent\r\nX-Injected: 1".to_owned(),
        ..HarnessSettings::default()
    };
    assert!(header_injection.validate().is_err());
}

#[test]
fn web_settings_validate_search_and_auto_bounds() {
    let missing_key = HarnessSettings {
        web_search: WebSearchSettings {
            brave: WebSearchProviderSettings {
                credential_ref: None,
                ..WebSearchProviderSettings::for_provider(WebSearchProviderId::Brave)
            },
            ..WebSearchSettings::default()
        },
        ..HarnessSettings::default()
    };
    assert!(missing_key.validate().is_err());
    let private_endpoint = HarnessSettings {
        web_search: WebSearchSettings {
            tavily: WebSearchProviderSettings {
                base_url: "http://127.0.0.1/search".to_owned(),
                credential_ref: Some("credential:env/TAVILY_API_KEY".to_owned()),
            },
            ..WebSearchSettings::default()
        },
        ..HarnessSettings::default()
    };
    assert!(private_endpoint.validate().is_err());
    let duplicate_auto = HarnessSettings {
        web_search: WebSearchSettings {
            auto: WebSearchAutoSettings {
                order: vec![
                    WebSearchProviderId::DuckDuckGo,
                    WebSearchProviderId::DuckDuckGo,
                ],
                ..WebSearchAutoSettings::default()
            },
            ..WebSearchSettings::default()
        },
        ..HarnessSettings::default()
    };
    assert!(duplicate_auto.validate().is_err());
    let empty_auto = HarnessSettings {
        web_search: WebSearchSettings {
            auto: WebSearchAutoSettings {
                order: Vec::new(),
                ..WebSearchAutoSettings::default()
            },
            ..WebSearchSettings::default()
        },
        ..HarnessSettings::default()
    };
    assert!(empty_auto.validate().is_err());
}
