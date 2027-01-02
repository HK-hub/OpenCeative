//! OTel 遥测配置、装配与生命周期集成测试。

mod common;

use std::sync::Arc;

use common::telemetry_otel::spawn_mock_collector;
use common::{TEST_AUTH_TOKEN, setup_session, temp_root};
use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_TELEMETRY_OTEL_ENABLED, KEY_TELEMETRY_OTEL_ENDPOINT,
    KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT,
};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, Harness, HarnessSettings, MockProvider, OtelError,
    OtelSettings, OtelSettingsError, UnconfiguredProvider, build_telemetry, resolve_headers,
    validate_headers,
};
use oc_core::{CoreService, Repositories, RuntimeConfig};
use oc_protocol::ApprovalDecision;
use serde_json::{Value as JsonValue, json};

#[tokio::test]
async fn build_telemetry_is_disabled_by_default_and_rejects_invalid_configuration() {
    let disabled = build_telemetry(&OtelSettings::default()).expect("默认禁用不报错");
    assert!(disabled.guard.is_none());
    disabled.sink.counter("turn.started", 1, &[]);

    let invalid = OtelSettings {
        enabled: true,
        endpoint: String::new(),
        ..OtelSettings::default()
    };
    assert!(matches!(
        build_telemetry(&invalid),
        Err(OtelError::InvalidSettings(
            OtelSettingsError::InvalidEndpoint
        ))
    ));
}

#[test]
fn otel_headers_validate_and_resolve_credential_references() {
    use std::collections::BTreeMap;

    let mut headers = BTreeMap::new();
    headers.insert("X-Tenant".to_owned(), "demo".to_owned());
    validate_headers(&headers).expect("合法请求头");

    let mut invalid = BTreeMap::new();
    invalid.insert("Bad Header".to_owned(), "value".to_owned());
    assert!(validate_headers(&invalid).is_err());
    invalid.clear();
    invalid.insert(
        "Authorization".to_owned(),
        "Bearer bad\r\nInjected".to_owned(),
    );
    assert!(validate_headers(&invalid).is_err());

    let root = temp_root("oc-otel-header-cred");
    let secret_path = root.join("secret.txt");
    std::fs::write(&secret_path, "token-123").expect("写凭据文件");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&secret_path, std::fs::Permissions::from_mode(0o600))
            .expect("设置 0600 权限");
    }
    let mut headers = BTreeMap::new();
    headers.insert("X-Tenant".to_owned(), "demo".to_owned());
    headers.insert(
        "Authorization".to_owned(),
        format!("credential:file/{}", secret_path.display()),
    );
    let credentials = oc_core::harness::FileCredentialProvider;
    let resolved = resolve_headers(&headers, &credentials).expect("解析请求头");
    assert_eq!(resolved.get("X-Tenant").map(String::as_str), Some("demo"));
    assert_eq!(
        resolved.get("Authorization").map(String::as_str),
        Some("token-123")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enabled_settings_export_to_otlp_http_and_shutdown_flushes() {
    let collector = spawn_mock_collector().await;
    let settings = OtelSettings {
        enabled: true,
        endpoint: collector.endpoint.clone(),
        export_timeout_ms: 2_000,
        export_interval_ms: 60_000,
        ..OtelSettings::default()
    };
    let setup = build_telemetry(&settings).expect("构建 OTLP 导出器");
    assert!(setup.guard.is_some());
    setup
        .sink
        .counter("tokens.input", 3, &[("model", "gpt-4o")]);
    tracing::info!("otlp-log-bridge-probe");
    let guard = setup.guard.expect("启用时存在关闭句柄");
    tokio::task::spawn_blocking(move || guard.shutdown())
        .await
        .expect("等待关闭任务")
        .expect("关闭刷出成功");
    let requests = collector.finish();
    assert!(
        requests.iter().any(|line| line.contains("/v1/metrics")),
        "关闭时必须向 OTLP/HTTP 指标端点刷出：{requests:?}"
    );
    assert!(
        requests.iter().any(|line| line.contains("/v1/logs")),
        "关闭时必须向 OTLP/HTTP 日志端点刷出：{requests:?}"
    );
}

async fn write_config(repositories: &Repositories, key: &str, value: JsonValue) {
    let service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    service
        .set(ConfigWrite {
            config_key: key.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value,
            expected_version: None,
            actor: "telemetry-otel-test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入配置");
}

#[tokio::test]
async fn telemetry_config_resolves_defaults_and_rejects_invalid_ratio() {
    let root = temp_root("oc-otel-config-defaults");
    let (repositories, _session_id) = setup_session(&root).await;
    let config_service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let defaults = RuntimeConfig::resolve(&config_service, &EffectiveScope::default())
        .await
        .expect("解析默认配置");
    assert!(!defaults.settings.telemetry.enabled);
    assert_eq!(
        defaults.settings.telemetry.service_name,
        "opencreative-core"
    );
    assert_eq!(defaults.settings.telemetry.sample_ratio_percent, 100);

    let invalid_ratio = config_service
        .set(ConfigWrite {
            config_key: KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(101),
            expected_version: None,
            actor: "telemetry-otel-test".to_owned(),
            reason: None,
        })
        .await;
    assert!(invalid_ratio.is_err(), "采样比例必须受配置中心约束");
}

#[tokio::test]
async fn telemetry_change_requires_restart() {
    let root = temp_root("oc-otel-config-reload");
    let (repositories, _session_id) = setup_session(&root).await;
    let config_service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let runtime = RuntimeConfig::resolve(&config_service, &EffectiveScope::default())
        .await
        .expect("解析默认配置");
    let provider = Arc::new(MockProvider::new(vec![]));
    let service = CoreService::with_provider_and_runtime_config(
        repositories.clone(),
        oc_core::CoreConfig::new(TEST_AUTH_TOKEN, "0.1.0"),
        provider as Arc<dyn ChatProvider>,
        runtime,
        oc_core::harness::SettingsOverrides::new(),
    )
    .expect("创建服务");
    assert!(!service.settings_reload_status().restart_required.any());

    write_config(
        &repositories,
        KEY_TELEMETRY_OTEL_ENDPOINT,
        json!("http://127.0.0.1:4318"),
    )
    .await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    assert!(
        service.settings_reload_status().restart_required.telemetry,
        "遥测设置变更必须标记需重启"
    );

    write_config(&repositories, KEY_TELEMETRY_OTEL_ENABLED, json!(true)).await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    let resolved = RuntimeConfig::resolve(&config_service, &EffectiveScope::default())
        .await
        .expect("解析更新后的配置");
    assert!(resolved.settings.telemetry.enabled);
    assert_eq!(
        resolved.settings.telemetry.endpoint,
        "http://127.0.0.1:4318"
    );
    service
        .shutdown_telemetry()
        .expect("默认内存遥测关闭为无操作");
}

#[tokio::test]
async fn harness_uses_memory_telemetry_by_default_and_rejects_invalid_otel_settings() {
    let root = temp_root("oc-otel-harness");
    let (repositories, _session_id) = setup_session(&root).await;
    let provider: Arc<dyn ChatProvider> = Arc::new(UnconfiguredProvider);
    let approvals = Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let harness = Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        approvals,
    )
    .expect("默认设置构造 Harness");
    assert!(
        harness.telemetry_guard.is_none(),
        "默认不得创建 OTel 导出器"
    );

    let provider: Arc<dyn ChatProvider> = Arc::new(UnconfiguredProvider);
    let approvals = Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let invalid = HarnessSettings {
        telemetry: OtelSettings {
            enabled: true,
            endpoint: String::new(),
            ..OtelSettings::default()
        },
        ..HarnessSettings::default()
    };
    assert!(Harness::new(&repositories, provider, invalid, approvals).is_err());
}
