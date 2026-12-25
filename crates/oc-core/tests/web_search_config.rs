//! Web 搜索配置迁移与运行时解析测试：v6 种子、provider 覆盖与 v5 兼容升级。

mod common;

use std::path::Path;
use std::sync::Arc;

use common::temp_root;
use oc_core::config_system::{
    ConfigError, ConfigFilter, ConfigResolver, ConfigScopeType, ConfigService, ConfigWrite,
    DefaultConfigValidator, EffectiveScope, KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY,
    KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL, KEY_TOOLS_WEB_SEARCH_MAX_RESULTS,
    KEY_TOOLS_WEB_SEARCH_PROVIDER, KEY_TOOLS_WEB_SEARCH_TAVILY_API_KEY,
    KEY_TOOLS_WEB_SEARCH_TAVILY_BASE_URL, KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
};
use oc_core::harness::web::WebSearchProviderId;
use oc_core::{RuntimeConfig, Store};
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
    assert_eq!(search.provider, WebSearchProviderId::DuckDuckGo);
    assert_eq!(
        search.selected().base_url,
        WebSearchProviderId::DuckDuckGo.default_endpoint()
    );
    assert!(search.duckduckgo.credential_ref.is_none());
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
    let expected: Vec<Value> = WebSearchProviderId::ALL
        .iter()
        .map(|id| json!(id.as_str()))
        .collect();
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
    ] {
        assert!(
            search_defs.iter().any(|item| item.config_key == key),
            "缺少配置定义 {key}"
        );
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
    assert_eq!(search.provider, WebSearchProviderId::Tavily);
    assert_eq!(search.timeout_ms, 12_000);
    assert_eq!(search.max_results, 3);
    assert_eq!(
        search.selected().base_url,
        "https://search.gateway.example/tavily"
    );
    assert_eq!(
        search.selected().credential_ref.as_deref(),
        Some("credential:env/CUSTOM_TAVILY_KEY")
    );

    let error = config
        .set(write(KEY_TOOLS_WEB_SEARCH_PROVIDER, json!("bing")))
        .await
        .expect_err("未知 provider 必须被拒绝");
    assert!(matches!(error, ConfigError::InvalidValue(_)));
}

async fn execute_sql(store: &Store, sql: &str) {
    store
        .database()
        .connection()
        .execute_unprepared(sql)
        .await
        .expect("执行测试 SQL");
}

async fn prepare_v5_database(database: &Path) {
    let store = Store::open(database).await.expect("首次打开数据库");
    execute_sql(&store, "DELETE FROM schema_migrations WHERE version = 6").await;
    execute_sql(
        &store,
        "DELETE FROM config_values WHERE config_key LIKE 'tools.web_search.%.%'",
    )
    .await;
    execute_sql(
        &store,
        "DELETE FROM config_definitions WHERE config_key LIKE 'tools.web_search.%.%'",
    )
    .await;
    execute_sql(
        &store,
        "UPDATE config_definitions SET default_value_json = '\"brave\"', constraints_json = '{\"allowed_values\":[\"brave\"]}' WHERE config_key = 'tools.web_search.provider'",
    )
    .await;
    execute_sql(
        &store,
        "INSERT INTO config_values (id, config_key, scope_type, scope_id, value_json, version, created_at_ms, updated_at_ms) VALUES ('legacy-base-url', 'tools.web_search.base_url', 'user', '', '\"https://brave.gateway.example/search\"', 1, 1, 1)",
    )
    .await;
    execute_sql(
        &store,
        "INSERT INTO config_values (id, config_key, scope_type, scope_id, value_json, version, created_at_ms, updated_at_ms) VALUES ('legacy-api-key', 'tools.web_search.api_key', 'user', '', '\"credential:env/OLD_BRAVE_KEY\"', 1, 1, 1)",
    )
    .await;
}

async fn assert_migrated_values(config: &ConfigService) {
    let scope = EffectiveScope::default();
    let base_url = config
        .resolve(KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL, &scope)
        .await
        .expect("解析 Brave 端点");
    assert_eq!(
        base_url.value,
        json!("https://brave.gateway.example/search")
    );
    let api_key = config
        .resolve(KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY, &scope)
        .await
        .expect("解析 Brave 凭据引用");
    assert_eq!(api_key.value, json!("credential:env/OLD_BRAVE_KEY"));
    let provider = config
        .resolve(KEY_TOOLS_WEB_SEARCH_PROVIDER, &scope)
        .await
        .expect("解析 provider 默认值");
    assert_eq!(provider.value, json!("duckduckgo"));

    let history = config
        .history(KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY, 10)
        .await
        .expect("读取迁移审计");
    assert!(
        history
            .iter()
            .any(|entry| entry.actor == "migration" && entry.new_value.is_some()),
        "迁移必须写入配置历史"
    );
}

#[tokio::test]
async fn v6_migration_copies_legacy_brave_overrides() {
    let root = temp_root("opencreative-web-search-migration");
    let database = root.join("core.db");
    prepare_v5_database(&database).await;
    let store = Store::open(&database).await.expect("升级后重开数据库");
    assert_migrated_values(&service(&store)).await;
}
