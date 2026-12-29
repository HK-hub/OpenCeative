//! 白盒测试：OTel 映射、属性脱敏、设置校验与遥测重启项。

use crate::harness::telemetry::otel::mapping::{
    ATTR_GEN_AI_AGENT_NAME, ATTR_GEN_AI_CONVERSATION_ID, ATTR_GEN_AI_OPERATION_NAME,
    ATTR_GEN_AI_PROVIDER_NAME, ATTR_GEN_AI_REQUEST_MODEL, ATTR_GEN_AI_TOKEN_MODALITY,
    ATTR_GEN_AI_TOOL_NAME, GENAI_DURATION_BUCKETS_SECONDS, MAX_ATTRIBUTE_VALUE_CHARS,
    MAX_ERROR_TYPE_CHARS, METRIC_GEN_AI_CACHE_READ_TOKENS, METRIC_GEN_AI_CACHE_WRITE_TOKENS,
    METRIC_GEN_AI_EXECUTE_TOOL_DURATION, METRIC_GEN_AI_INFERENCE_DURATION,
    METRIC_GEN_AI_INPUT_TOKENS, METRIC_GEN_AI_INVOKE_AGENT_DURATION, METRIC_GEN_AI_OUTPUT_TOKENS,
    OtelSpanKind, map_counter, map_histogram_ms, map_span, sanitize_error_type,
};
use crate::harness::telemetry::otel::settings::{
    MAX_OTEL_EXPORT_INTERVAL_MS, MAX_OTEL_EXPORT_TIMEOUT_MS, OtelSettings, OtelSettingsError,
};
use crate::harness::telemetry::{ATTR_MODEL, ATTR_SESSION_ID, ATTR_TOOL, SpanSpec};
use crate::runtime_config::reload::RestartRequirements;

const PROVIDER: &str = "openai";

fn attr<'a>(attributes: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(candidate, _)| candidate == key)
        .map(|(_, value)| value.as_str())
}

#[test]
fn maps_model_call_span_to_genai_client_inference() {
    let model = map_span(
        &SpanSpec::new("model.call")
            .with_attribute(ATTR_MODEL, "gpt-4o")
            .with_attribute(ATTR_SESSION_ID, "sess-1"),
        PROVIDER,
    );
    assert_eq!(model.name, "chat gpt-4o");
    assert_eq!(model.kind, OtelSpanKind::Client);
    assert_eq!(
        attr(&model.attributes, ATTR_GEN_AI_OPERATION_NAME),
        Some("chat")
    );
    assert_eq!(
        attr(&model.attributes, ATTR_GEN_AI_REQUEST_MODEL),
        Some("gpt-4o")
    );
    assert_eq!(
        attr(&model.attributes, ATTR_GEN_AI_PROVIDER_NAME),
        Some(PROVIDER)
    );
    assert_eq!(
        attr(&model.attributes, ATTR_GEN_AI_CONVERSATION_ID),
        Some("sess-1")
    );
}

#[test]
fn maps_tool_and_turn_spans_to_genai_internal_operations() {
    let tool = map_span(
        &SpanSpec::new("tool.execute")
            .with_attribute(ATTR_TOOL, "read_file")
            .with_attribute(ATTR_SESSION_ID, "sess-1"),
        PROVIDER,
    );
    assert_eq!(tool.name, "execute_tool read_file");
    assert_eq!(tool.kind, OtelSpanKind::Internal);
    assert_eq!(
        attr(&tool.attributes, ATTR_GEN_AI_OPERATION_NAME),
        Some("execute_tool")
    );
    assert_eq!(
        attr(&tool.attributes, ATTR_GEN_AI_TOOL_NAME),
        Some("read_file")
    );
    assert_eq!(
        attr(&tool.attributes, ATTR_GEN_AI_CONVERSATION_ID),
        Some("sess-1")
    );

    let turn = map_span(
        &SpanSpec::new("turn").with_attribute(ATTR_SESSION_ID, "sess-1"),
        PROVIDER,
    );
    assert_eq!(turn.name, "invoke_agent opencreative");
    assert_eq!(turn.kind, OtelSpanKind::Internal);
    assert_eq!(
        attr(&turn.attributes, ATTR_GEN_AI_OPERATION_NAME),
        Some("invoke_agent")
    );
    assert_eq!(
        attr(&turn.attributes, ATTR_GEN_AI_AGENT_NAME),
        Some("opencreative")
    );
    assert_eq!(
        attr(&turn.attributes, ATTR_GEN_AI_CONVERSATION_ID),
        Some("sess-1")
    );
}

#[test]
fn keeps_unknown_span_name_and_passthrough_attributes() {
    let custom = map_span(
        &SpanSpec::new("custom.operation").with_attribute("foo", "bar"),
        PROVIDER,
    );
    assert_eq!(custom.name, "custom.operation");
    assert_eq!(custom.kind, OtelSpanKind::Internal);
    assert_eq!(attr(&custom.attributes, "foo"), Some("bar"));
    assert_eq!(attr(&custom.attributes, ATTR_GEN_AI_OPERATION_NAME), None);
}

#[test]
fn maps_token_counters_to_genai_usage_metrics() {
    let input = map_counter("tokens.input", &[(ATTR_MODEL, "gpt-4o")], PROVIDER);
    assert_eq!(input.name, METRIC_GEN_AI_INPUT_TOKENS);
    assert_eq!(input.unit, "{token}");
    assert_eq!(input.scale, 1.0);
    assert_eq!(
        attr(&input.attributes, ATTR_GEN_AI_OPERATION_NAME),
        Some("chat")
    );
    assert_eq!(
        attr(&input.attributes, ATTR_GEN_AI_PROVIDER_NAME),
        Some(PROVIDER)
    );
    assert_eq!(
        attr(&input.attributes, ATTR_GEN_AI_TOKEN_MODALITY),
        Some("text")
    );
    assert_eq!(
        attr(&input.attributes, ATTR_GEN_AI_REQUEST_MODEL),
        Some("gpt-4o")
    );
    assert_eq!(
        map_counter("tokens.output", &[], PROVIDER).name,
        METRIC_GEN_AI_OUTPUT_TOKENS
    );
    assert_eq!(
        map_counter("tokens.cache_read", &[], PROVIDER).name,
        METRIC_GEN_AI_CACHE_READ_TOKENS
    );
    assert_eq!(
        map_counter("tokens.cache_write", &[], PROVIDER).name,
        METRIC_GEN_AI_CACHE_WRITE_TOKENS
    );
}

#[test]
fn maps_duration_histograms_to_genai_metrics_in_seconds() {
    let model = map_histogram_ms("model.latency_ms", &[(ATTR_MODEL, "gpt-4o")], PROVIDER);
    assert_eq!(model.name, METRIC_GEN_AI_INFERENCE_DURATION);
    assert_eq!(model.unit, "s");
    assert_eq!(model.scale, 0.001);
    assert_eq!(model.boundaries, Some(GENAI_DURATION_BUCKETS_SECONDS));
    assert_eq!(
        attr(&model.attributes, ATTR_GEN_AI_OPERATION_NAME),
        Some("chat")
    );
    assert_eq!(
        attr(&model.attributes, ATTR_GEN_AI_PROVIDER_NAME),
        Some(PROVIDER)
    );

    let tool = map_histogram_ms("tool.latency_ms", &[(ATTR_TOOL, "read_file")], PROVIDER);
    assert_eq!(tool.name, METRIC_GEN_AI_EXECUTE_TOOL_DURATION);
    assert_eq!(
        attr(&tool.attributes, ATTR_GEN_AI_TOOL_NAME),
        Some("read_file")
    );
    assert_eq!(
        attr(&tool.attributes, ATTR_GEN_AI_OPERATION_NAME),
        Some("execute_tool")
    );

    let turn = map_histogram_ms("turn.latency_ms", &[], PROVIDER);
    assert_eq!(turn.name, METRIC_GEN_AI_INVOKE_AGENT_DURATION);
    assert_eq!(
        attr(&turn.attributes, ATTR_GEN_AI_OPERATION_NAME),
        Some("invoke_agent")
    );
}

#[test]
fn keeps_custom_metrics_with_original_names_and_units() {
    let counter = map_counter("turn.started", &[], PROVIDER);
    assert_eq!(counter.name, "turn.started");
    assert_eq!(counter.unit, "1");
    assert!(counter.attributes.is_empty());

    let histogram = map_histogram_ms("custom.latency_ms", &[], PROVIDER);
    assert_eq!(histogram.name, "custom.latency_ms");
    assert_eq!(histogram.unit, "ms");
    assert_eq!(histogram.scale, 1.0);
    assert_eq!(histogram.boundaries, None);
}

#[test]
fn drops_sensitive_keys_truncates_values_and_cleans_error_type() {
    let long_value = "x".repeat(MAX_ATTRIBUTE_VALUE_CHARS + 500);
    let plan = map_span(
        &SpanSpec::new("model.call")
            .with_attribute(ATTR_MODEL, "gpt-4o")
            .with_attribute("content", "secret prompt")
            .with_attribute("tool_arguments", "{\"path\":\"/etc/passwd\"}")
            .with_attribute("system_prompt", "hidden")
            .with_attribute("note", long_value),
        PROVIDER,
    );
    let keys: Vec<&str> = plan
        .attributes
        .iter()
        .map(|(key, _)| key.as_str())
        .collect();
    assert!(!keys.iter().any(|key| key.contains("content")));
    assert!(!keys.iter().any(|key| key.contains("argument")));
    assert!(!keys.iter().any(|key| key.contains("prompt")));
    assert_eq!(
        attr(&plan.attributes, "note")
            .map(str::chars)
            .map(|chars| chars.count()),
        Some(MAX_ATTRIBUTE_VALUE_CHARS)
    );

    assert_eq!(
        sanitize_error_type("provider_overloaded"),
        "provider_overloaded"
    );
    assert_eq!(sanitize_error_type("bad\ncode\u{7} "), "badcode");
    assert_eq!(sanitize_error_type("   "), "error");
    assert_eq!(
        sanitize_error_type(&"e".repeat(MAX_ERROR_TYPE_CHARS + 10))
            .chars()
            .count(),
        MAX_ERROR_TYPE_CHARS
    );
}

#[test]
fn otel_settings_defaults_and_endpoint_validation() {
    let defaults = OtelSettings::default();
    assert!(!defaults.enabled);
    assert!(defaults.validate().is_ok());
    assert_eq!(defaults.sample_ratio(), 1.0);

    let missing_endpoint = OtelSettings {
        enabled: true,
        ..OtelSettings::default()
    };
    assert_eq!(
        missing_endpoint.validate(),
        Err(OtelSettingsError::InvalidEndpoint)
    );

    let bad_scheme = OtelSettings {
        enabled: true,
        endpoint: "ftp://collector.example.com".to_owned(),
        ..OtelSettings::default()
    };
    assert_eq!(
        bad_scheme.validate(),
        Err(OtelSettingsError::InvalidEndpoint)
    );

    let valid = OtelSettings {
        enabled: true,
        endpoint: "http://127.0.0.1:4318".to_owned(),
        sample_ratio_percent: 25,
        ..OtelSettings::default()
    };
    assert!(valid.validate().is_ok());
    assert_eq!(valid.sample_ratio(), 0.25);
}

#[test]
fn otel_settings_rejects_out_of_range_values() {
    let bad_ratio = OtelSettings {
        sample_ratio_percent: 101,
        ..OtelSettings::default()
    };
    assert_eq!(
        bad_ratio.validate(),
        Err(OtelSettingsError::InvalidSampleRatio)
    );

    let bad_timeout = OtelSettings {
        export_timeout_ms: MAX_OTEL_EXPORT_TIMEOUT_MS + 1,
        ..OtelSettings::default()
    };
    assert_eq!(
        bad_timeout.validate(),
        Err(OtelSettingsError::InvalidExportTimeout)
    );

    let bad_interval = OtelSettings {
        export_interval_ms: MAX_OTEL_EXPORT_INTERVAL_MS + 1,
        ..OtelSettings::default()
    };
    assert_eq!(
        bad_interval.validate(),
        Err(OtelSettingsError::InvalidExportInterval)
    );

    let bad_service = OtelSettings {
        service_name: "bad name".to_owned(),
        ..OtelSettings::default()
    };
    assert_eq!(
        bad_service.validate(),
        Err(OtelSettingsError::InvalidServiceName)
    );

    let bad_provider = OtelSettings {
        genai_provider_name: String::new(),
        ..OtelSettings::default()
    };
    assert_eq!(
        bad_provider.validate(),
        Err(OtelSettingsError::InvalidProviderName)
    );
}

#[test]
fn restart_requirements_include_telemetry_changes() {
    let default = RestartRequirements::default();
    assert!(!default.any());
    let telemetry = RestartRequirements {
        telemetry: true,
        ..RestartRequirements::default()
    };
    assert!(telemetry.any());
}
