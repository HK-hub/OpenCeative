//! OpenTelemetry 适配器：GenAI 语义约定映射、OTLP/HTTP 导出与关闭刷出。
//!
//! 适配器只使用注入的 SDK `Tracer`/`Meter`，不安装全局 provider，不读取
//! `OTEL_*` 自动配置；默认禁用时不创建任何 exporter 或网络传输。

mod error;
mod exporter;
pub(crate) mod mapping;
pub(crate) mod settings;
mod sink;

pub use error::OtelError;
pub use exporter::{OtelGuard, TelemetrySetup, build_telemetry, resolve_headers};
pub use settings::{
    DEFAULT_OTEL_ENABLED, DEFAULT_OTEL_ENDPOINT, DEFAULT_OTEL_EXPORT_INTERVAL_MS,
    DEFAULT_OTEL_EXPORT_TIMEOUT_MS, DEFAULT_OTEL_GENAI_PROVIDER_NAME,
    DEFAULT_OTEL_SAMPLE_RATIO_PERCENT, DEFAULT_OTEL_SERVICE_NAME, MAX_OTEL_EXPORT_INTERVAL_MS,
    MAX_OTEL_EXPORT_TIMEOUT_MS, MAX_OTEL_HEADER_VALUE_CHARS, MAX_OTEL_HEADERS, MAX_OTEL_NAME_CHARS,
    MAX_OTEL_PROVIDER_NAME_CHARS, MIN_OTEL_EXPORT_INTERVAL_MS, MIN_OTEL_EXPORT_TIMEOUT_MS,
    OtelSettings, OtelSettingsError, validate_headers,
};
pub use sink::OtelTelemetry;
