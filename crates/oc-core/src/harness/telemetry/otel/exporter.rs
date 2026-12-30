//! OTel SDK provider 装配、OTLP/HTTP 导出与关闭刷出。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use opentelemetry::metrics::MeterProvider as _;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry::{KeyValue, Value};
use opentelemetry_otlp::{
    MetricExporter, Protocol, SpanExporter, WithExportConfig, WithHttpConfig,
};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider, Temporality};
use opentelemetry_sdk::trace::{BatchConfig, BatchSpanProcessor, Sampler, SdkTracerProvider};

use crate::harness::credentials::{CompositeCredentialProvider, CredentialProvider, ExposeSecret};

use super::super::TelemetrySink;
use super::super::in_memory::InMemoryTelemetry;
use super::error::OtelError;
use super::settings::OtelSettings;
use super::sink::OtelTelemetry;

/// instrumentation scope 名称。
const INSTRUMENTATION_SCOPE: &str = "opencreative-core";
/// 服务版本资源属性值。
const SERVICE_VERSION: &str = env!("CARGO_PKG_VERSION");
/// 资源属性键：服务版本。
const ATTR_SERVICE_VERSION: &str = "service.version";
/// OTLP/HTTP trace 信号路径。
const TRACES_SIGNAL_PATH: &str = "/v1/traces";
/// OTLP/HTTP metrics 信号路径。
const METRICS_SIGNAL_PATH: &str = "/v1/metrics";

/// 遥测装配结果：端口实现与可选的 OTel 关闭句柄。
pub struct TelemetrySetup {
    /// 注入运行时的遥测端口。
    pub sink: Arc<dyn TelemetrySink>,
    /// 启用 OTel 时的关闭句柄；禁用时为 `None`。
    pub guard: Option<OtelGuard>,
}

/// OTel 关闭句柄：持有 SDK provider 并在退出时刷出缓冲。
#[derive(Clone)]
pub struct OtelGuard {
    tracer_provider: SdkTracerProvider,
    meter_provider: SdkMeterProvider,
}

impl OtelGuard {
    /// 刷出并关闭 meter/tracer provider；重复调用安全。
    pub fn shutdown(&self) -> Result<(), OtelError> {
        self.meter_provider
            .shutdown()
            .map_err(|error| OtelError::Shutdown(error.to_string()))?;
        self.tracer_provider
            .shutdown()
            .map_err(|error| OtelError::Shutdown(error.to_string()))?;
        Ok(())
    }
}

/// 按配置装配遥测：禁用时返回 `InMemoryTelemetry` 且不创建任何 exporter。
pub fn build_telemetry(settings: &OtelSettings) -> Result<TelemetrySetup, OtelError> {
    settings.validate()?;
    if !settings.enabled {
        return Ok(TelemetrySetup {
            sink: Arc::new(InMemoryTelemetry::new()),
            guard: None,
        });
    }
    let (tracer_provider, meter_provider) = build_providers(settings)?;
    let tracer = tracer_provider.tracer(INSTRUMENTATION_SCOPE);
    let meter = meter_provider.meter(INSTRUMENTATION_SCOPE);
    let sink = OtelTelemetry::new(tracer, meter, settings.genai_provider_name.clone());
    Ok(TelemetrySetup {
        sink: Arc::new(sink),
        guard: Some(OtelGuard {
            tracer_provider,
            meter_provider,
        }),
    })
}

fn build_providers(
    settings: &OtelSettings,
) -> Result<(SdkTracerProvider, SdkMeterProvider), OtelError> {
    let resource = build_resource(settings);
    let timeout = Duration::from_millis(settings.export_timeout_ms);
    let headers = resolve_headers(&settings.headers, &CompositeCredentialProvider::builtin())?;
    let http_headers: HashMap<String, String> = headers.into_iter().collect();
    let span_exporter = SpanExporter::builder()
        .with_http()
        .with_endpoint(signal_endpoint(&settings.endpoint, TRACES_SIGNAL_PATH))
        .with_protocol(Protocol::HttpBinary)
        .with_timeout(timeout)
        .with_headers(http_headers.clone())
        .build()
        .map_err(|error| OtelError::Exporter(error.to_string()))?;
    let batch = BatchSpanProcessor::builder(span_exporter)
        .with_batch_config(BatchConfig::default())
        .build();
    let tracer_provider = SdkTracerProvider::builder()
        .with_resource(resource.clone())
        .with_sampler(Sampler::ParentBased(Box::new(Sampler::TraceIdRatioBased(
            settings.sample_ratio(),
        ))))
        .with_span_processor(batch)
        .build();
    let metric_exporter = MetricExporter::builder()
        .with_http()
        .with_endpoint(signal_endpoint(&settings.endpoint, METRICS_SIGNAL_PATH))
        .with_protocol(Protocol::HttpBinary)
        .with_timeout(timeout)
        .with_headers(http_headers)
        .with_temporality(Temporality::Cumulative)
        .build()
        .map_err(|error| OtelError::Exporter(error.to_string()))?;
    let reader = PeriodicReader::builder(metric_exporter)
        .with_interval(Duration::from_millis(settings.export_interval_ms))
        .build();
    let meter_provider = SdkMeterProvider::builder()
        .with_resource(resource)
        .with_reader(reader)
        .build();
    Ok((tracer_provider, meter_provider))
}

/// 解析 OTLP 请求头：`credential:` 前缀通过凭据提供者解析，其余按字面值使用。
pub fn resolve_headers(
    headers: &std::collections::BTreeMap<String, String>,
    credentials: &dyn CredentialProvider,
) -> Result<HashMap<String, String>, OtelError> {
    let mut resolved = HashMap::with_capacity(headers.len());
    for (name, value) in headers {
        let value = if value.starts_with("credential:") {
            credentials
                .resolve(value)
                .map_err(|error| OtelError::Credential(format!("{name}：{error}")))?
                .expose_secret()
                .to_owned()
        } else {
            value.clone()
        };
        resolved.insert(name.clone(), value);
    }
    Ok(resolved)
}

fn build_resource(settings: &OtelSettings) -> Resource {
    Resource::builder_empty()
        .with_service_name(Value::from(settings.service_name.clone()))
        .with_attributes(vec![KeyValue::new(
            ATTR_SERVICE_VERSION,
            SERVICE_VERSION.to_owned(),
        )])
        .build()
}

fn signal_endpoint(base: &str, path: &str) -> String {
    format!("{}{path}", base.trim_end_matches('/'))
}
