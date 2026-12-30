//! 租约与 OpenTelemetry 设置解析（含 OTLP headers 对象）。

use std::collections::BTreeMap;

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_LEASE_RENEW_INTERVAL_MS, KEY_LEASE_TTL_MS,
    KEY_TELEMETRY_OTEL_ENABLED, KEY_TELEMETRY_OTEL_ENDPOINT, KEY_TELEMETRY_OTEL_EXPORT_INTERVAL_MS,
    KEY_TELEMETRY_OTEL_EXPORT_TIMEOUT_MS, KEY_TELEMETRY_OTEL_GENAI_PROVIDER_NAME,
    KEY_TELEMETRY_OTEL_HEADERS, KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT,
    KEY_TELEMETRY_OTEL_SERVICE_NAME,
};
use crate::harness::lease::LeaseSettings;
use crate::harness::telemetry::OtelSettings;
use crate::runtime_config::readers::{
    bool_value, invalid_value, json_value, string_value, u64_value,
};
use crate::runtime_config::types::RuntimeConfigError;

pub(super) async fn resolve_lease_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<LeaseSettings, RuntimeConfigError> {
    let settings = LeaseSettings {
        ttl_ms: u64_value(resolver, KEY_LEASE_TTL_MS, scope).await?,
        renew_interval_ms: u64_value(resolver, KEY_LEASE_RENEW_INTERVAL_MS, scope).await?,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_LEASE_TTL_MS, error))?;
    Ok(settings)
}

pub(super) async fn resolve_telemetry_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<OtelSettings, RuntimeConfigError> {
    let sample_ratio_percent =
        u64_value(resolver, KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT, scope).await?;
    Ok(OtelSettings {
        enabled: bool_value(resolver, KEY_TELEMETRY_OTEL_ENABLED, scope).await?,
        endpoint: string_value(resolver, KEY_TELEMETRY_OTEL_ENDPOINT, scope).await?,
        service_name: string_value(resolver, KEY_TELEMETRY_OTEL_SERVICE_NAME, scope).await?,
        genai_provider_name: string_value(resolver, KEY_TELEMETRY_OTEL_GENAI_PROVIDER_NAME, scope)
            .await?,
        sample_ratio_percent: u8::try_from(sample_ratio_percent).map_err(|_| {
            invalid_value(
                KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT,
                "超出 u8 可表示范围",
            )
        })?,
        export_timeout_ms: u64_value(resolver, KEY_TELEMETRY_OTEL_EXPORT_TIMEOUT_MS, scope).await?,
        export_interval_ms: u64_value(resolver, KEY_TELEMETRY_OTEL_EXPORT_INTERVAL_MS, scope)
            .await?,
        headers: resolve_otel_headers(resolver, scope).await?,
    })
}

async fn resolve_otel_headers(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<BTreeMap<String, String>, RuntimeConfigError> {
    let value = json_value(resolver, KEY_TELEMETRY_OTEL_HEADERS, scope).await?;
    let Some(object) = value.as_object() else {
        return Err(invalid_value(KEY_TELEMETRY_OTEL_HEADERS, "期望 JSON 对象"));
    };
    let mut headers = BTreeMap::new();
    for (name, value) in object {
        let Some(text) = value.as_str() else {
            return Err(invalid_value(
                KEY_TELEMETRY_OTEL_HEADERS,
                format!("请求头 {name} 的值必须是字符串"),
            ));
        };
        headers.insert(name.clone(), text.to_owned());
    }
    Ok(headers)
}
