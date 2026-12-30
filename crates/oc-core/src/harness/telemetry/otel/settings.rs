//! OTel 导出配置：全部可调参数来自配置中心并在此校验。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 默认关闭遥测导出（默认不上传任何遥测）。
pub const DEFAULT_OTEL_ENABLED: bool = false;
/// 默认 OTLP/HTTP 基础端点；空字符串表示未配置。
pub const DEFAULT_OTEL_ENDPOINT: &str = "";
/// 默认 `service.name` 资源属性。
pub const DEFAULT_OTEL_SERVICE_NAME: &str = "opencreative-core";
/// 默认 `gen_ai.provider.name` 属性（与默认 `openai_chat` 协议对齐）。
pub const DEFAULT_OTEL_GENAI_PROVIDER_NAME: &str = "openai";
/// 默认采样比例（百分比）。
pub const DEFAULT_OTEL_SAMPLE_RATIO_PERCENT: u8 = 100;
/// 默认单次导出超时（毫秒）。
pub const DEFAULT_OTEL_EXPORT_TIMEOUT_MS: u64 = 10_000;
/// 默认指标导出间隔（毫秒）。
pub const DEFAULT_OTEL_EXPORT_INTERVAL_MS: u64 = 60_000;
/// 导出超时下界（毫秒）。
pub const MIN_OTEL_EXPORT_TIMEOUT_MS: u64 = 100;
/// 导出超时上界（毫秒）。
pub const MAX_OTEL_EXPORT_TIMEOUT_MS: u64 = 60_000;
/// 指标导出间隔下界（毫秒）。
pub const MIN_OTEL_EXPORT_INTERVAL_MS: u64 = 1_000;
/// 指标导出间隔上界（毫秒）。
pub const MAX_OTEL_EXPORT_INTERVAL_MS: u64 = 600_000;
/// `service.name` 最大字符数。
pub const MAX_OTEL_NAME_CHARS: usize = 128;
/// `gen_ai.provider.name` 最大字符数。
pub const MAX_OTEL_PROVIDER_NAME_CHARS: usize = 64;
/// OTLP 请求头最大数量。
pub const MAX_OTEL_HEADERS: usize = 32;
/// 单个 OTLP 请求头值最大字符数。
pub const MAX_OTEL_HEADER_VALUE_CHARS: usize = 4_096;
/// OTLP 端点最大字符数。
const MAX_OTEL_ENDPOINT_CHARS: usize = 2_048;
/// 采样比例上限（百分比）。
const MAX_SAMPLE_RATIO_PERCENT: u8 = 100;

/// OTel 导出设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtelSettings {
    /// 是否启用 OTLP 导出；关闭时不创建任何 exporter。
    pub enabled: bool,
    /// OTLP/HTTP 基础端点（例如 `http://127.0.0.1:4318`）；启用时必填。
    pub endpoint: String,
    /// 资源属性 `service.name`。
    pub service_name: String,
    /// 写入 `gen_ai.provider.name` 的稳定 provider 标识。
    pub genai_provider_name: String,
    /// 根 span 采样比例（百分比，0..=100）。
    pub sample_ratio_percent: u8,
    /// 单次导出请求超时（毫秒）。
    pub export_timeout_ms: u64,
    /// 指标周期导出间隔（毫秒）。
    pub export_interval_ms: u64,
    /// 附加到 OTLP HTTP 请求的头部（非密钥值；密钥使用 `credential:` 引用）。
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

impl Default for OtelSettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_OTEL_ENABLED,
            endpoint: DEFAULT_OTEL_ENDPOINT.to_owned(),
            service_name: DEFAULT_OTEL_SERVICE_NAME.to_owned(),
            genai_provider_name: DEFAULT_OTEL_GENAI_PROVIDER_NAME.to_owned(),
            sample_ratio_percent: DEFAULT_OTEL_SAMPLE_RATIO_PERCENT,
            export_timeout_ms: DEFAULT_OTEL_EXPORT_TIMEOUT_MS,
            export_interval_ms: DEFAULT_OTEL_EXPORT_INTERVAL_MS,
            headers: BTreeMap::new(),
        }
    }
}

impl OtelSettings {
    /// 校验范围与组合约束；非法配置必须使启动失败而不是静默降级。
    pub fn validate(&self) -> Result<(), OtelSettingsError> {
        if self.enabled && !is_valid_endpoint(&self.endpoint) {
            return Err(OtelSettingsError::InvalidEndpoint);
        }
        if !validate_name(&self.service_name, MAX_OTEL_NAME_CHARS) {
            return Err(OtelSettingsError::InvalidServiceName);
        }
        if !validate_name(&self.genai_provider_name, MAX_OTEL_PROVIDER_NAME_CHARS) {
            return Err(OtelSettingsError::InvalidProviderName);
        }
        if self.sample_ratio_percent > MAX_SAMPLE_RATIO_PERCENT {
            return Err(OtelSettingsError::InvalidSampleRatio);
        }
        if !(MIN_OTEL_EXPORT_TIMEOUT_MS..=MAX_OTEL_EXPORT_TIMEOUT_MS)
            .contains(&self.export_timeout_ms)
        {
            return Err(OtelSettingsError::InvalidExportTimeout);
        }
        if !(MIN_OTEL_EXPORT_INTERVAL_MS..=MAX_OTEL_EXPORT_INTERVAL_MS)
            .contains(&self.export_interval_ms)
        {
            return Err(OtelSettingsError::InvalidExportInterval);
        }
        validate_headers(&self.headers)?;
        Ok(())
    }

    /// 根 span 采样比例（0.0..=1.0）。
    pub fn sample_ratio(&self) -> f64 {
        f64::from(self.sample_ratio_percent) / 100.0
    }
}

/// 校验 OTLP 请求头：名称必须是 HTTP token，值不得含 CR/LF 与控制字符。
pub fn validate_headers(headers: &BTreeMap<String, String>) -> Result<(), OtelSettingsError> {
    if headers.len() > MAX_OTEL_HEADERS {
        return Err(OtelSettingsError::InvalidHeaders(format!(
            "最多允许 {MAX_OTEL_HEADERS} 个请求头"
        )));
    }
    for (name, value) in headers {
        if name.is_empty()
            || name.len() > 128
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            return Err(OtelSettingsError::InvalidHeaders(format!(
                "请求头名称无效：{name}"
            )));
        }
        if value.chars().count() > MAX_OTEL_HEADER_VALUE_CHARS
            || value.chars().any(char::is_control)
        {
            return Err(OtelSettingsError::InvalidHeaders(format!(
                "请求头 {name} 的值含控制字符或超过上限"
            )));
        }
    }
    Ok(())
}

fn is_valid_endpoint(endpoint: &str) -> bool {
    let trimmed = endpoint.trim();
    if trimmed.is_empty()
        || trimmed != endpoint
        || endpoint.chars().count() > MAX_OTEL_ENDPOINT_CHARS
        || endpoint
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Some(rest) = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    !host.is_empty()
}

fn validate_name(value: &str, max_chars: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= max_chars
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// OTel 设置校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OtelSettingsError {
    /// 启用时端点缺失或不是合法 `http(s)` URL。
    #[error("telemetry.otel.endpoint 在启用时必须是合法的 http(s) URL")]
    InvalidEndpoint,
    /// 服务名称无效。
    #[error(
        "telemetry.otel.service_name 必须非空、无空白与控制字符且不超过 {MAX_OTEL_NAME_CHARS} 字符"
    )]
    InvalidServiceName,
    /// GenAI provider 名称无效。
    #[error(
        "telemetry.otel.genai_provider_name 必须非空、无空白与控制字符且不超过 {MAX_OTEL_PROVIDER_NAME_CHARS} 字符"
    )]
    InvalidProviderName,
    /// 采样比例越界。
    #[error("telemetry.otel.sample_ratio_percent 必须在 0..={MAX_SAMPLE_RATIO_PERCENT} 之间")]
    InvalidSampleRatio,
    /// 导出超时越界。
    #[error(
        "telemetry.otel.export_timeout_ms 必须在 {MIN_OTEL_EXPORT_TIMEOUT_MS}..={MAX_OTEL_EXPORT_TIMEOUT_MS} 之间"
    )]
    InvalidExportTimeout,
    /// 指标导出间隔越界。
    #[error(
        "telemetry.otel.export_interval_ms 必须在 {MIN_OTEL_EXPORT_INTERVAL_MS}..={MAX_OTEL_EXPORT_INTERVAL_MS} 之间"
    )]
    InvalidExportInterval,
    /// OTLP 请求头配置无效。
    #[error("telemetry.otel.headers 无效：{0}")]
    InvalidHeaders(String),
}
