//! 基线种子：OpenTelemetry 导出开关、端点、采样与批量参数。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_TELEMETRY_OTEL_ENABLED, KEY_TELEMETRY_OTEL_ENDPOINT, KEY_TELEMETRY_OTEL_EXPORT_INTERVAL_MS,
    KEY_TELEMETRY_OTEL_EXPORT_TIMEOUT_MS, KEY_TELEMETRY_OTEL_GENAI_PROVIDER_NAME,
    KEY_TELEMETRY_OTEL_HEADERS, KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT,
    KEY_TELEMETRY_OTEL_SERVICE_NAME,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 8] = [
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_ENABLED,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","observability"]"#,
        value_type: "boolean",
        default_value_json: "false",
        description: "是否启用 OpenTelemetry OTLP/HTTP 导出；默认关闭，不产生任何网络遥测",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_ENDPOINT,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","endpoint"]"#,
        value_type: "string",
        default_value_json: "\"\"",
        description: "OTLP/HTTP 基础端点（例如 http://127.0.0.1:4318）；启用时必须为合法 http(s) URL",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_SERVICE_NAME,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","resource"]"#,
        value_type: "string",
        default_value_json: "\"opencreative-core\"",
        description: "OTel 资源属性 service.name（非空、无空白、不超过 128 字符）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_GENAI_PROVIDER_NAME,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","genai"]"#,
        value_type: "string",
        default_value_json: "\"openai\"",
        description: "写入 gen_ai.provider.name 的稳定 provider 标识（非空、不超过 64 字符）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_SAMPLE_RATIO_PERCENT,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","sampling"]"#,
        value_type: "integer",
        default_value_json: "100",
        description: "根 span 采样比例（百分比 0..=100；100 表示全采样）",
        constraints_json: r#"{"min":0,"max":100}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_EXPORT_TIMEOUT_MS,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "10000",
        description: "单次导出请求超时（100..=60000 毫秒）",
        constraints_json: r#"{"min":100,"max":60000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_EXPORT_INTERVAL_MS,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","interval"]"#,
        value_type: "duration_ms",
        default_value_json: "60000",
        description: "指标周期导出间隔（1000..=600000 毫秒）",
        constraints_json: r#"{"min":1000,"max":600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TELEMETRY_OTEL_HEADERS,
        category: "telemetry",
        tags_json: r#"["telemetry","otel","headers"]"#,
        value_type: "json",
        default_value_json: "{}",
        description: "附加到 OTLP HTTP 请求的头部对象；密钥值使用 credential:<ref>，不得写入明文",
        constraints_json: "{}",
        is_secret_ref: false,
    },
];
