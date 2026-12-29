//! OTel 遥测适配器集成测试：GenAI span/指标映射与 TelemetrySink 端口契约。

mod common;

use common::telemetry_otel::{
    MetricSnapshot, PointSnapshot, TEST_PROVIDER_NAME, attr_value, find_metric, metric_snapshots,
    otel_harness, span_by_name,
};
use oc_core::harness::telemetry::{InMemoryTelemetry, SpanSpec, SpanStatus, TelemetrySink};
use opentelemetry::trace::{SpanKind, Status};

#[test]
fn exports_model_span_with_genai_attributes() {
    let harness = otel_harness();
    let span = harness.sink.span(
        SpanSpec::new("model.call")
            .with_attribute("model", "gpt-4o")
            .with_attribute("session_id", "sess-1"),
    );
    span.finish(SpanStatus::Ok);
    let spans = harness.finished_spans();
    let model = span_by_name(&spans, "chat gpt-4o");
    assert_eq!(model.span_kind, SpanKind::Client);
    assert_eq!(model.status, Status::Ok);
    assert_eq!(
        attr_value(model, "gen_ai.operation.name").as_deref(),
        Some("chat")
    );
    assert_eq!(
        attr_value(model, "gen_ai.provider.name").as_deref(),
        Some(TEST_PROVIDER_NAME)
    );
    assert_eq!(
        attr_value(model, "gen_ai.request.model").as_deref(),
        Some("gpt-4o")
    );
    assert_eq!(
        attr_value(model, "gen_ai.conversation.id").as_deref(),
        Some("sess-1")
    );
    harness.shutdown();
}

#[test]
fn exports_tool_and_turn_spans_and_error_status() {
    let harness = otel_harness();
    let tool = harness.sink.span(
        SpanSpec::new("tool.execute")
            .with_attribute("tool", "read_file")
            .with_attribute("session_id", "sess-1"),
    );
    tool.finish(SpanStatus::Error("tool_error".to_owned()));
    let turn = harness
        .sink
        .span(SpanSpec::new("turn").with_attribute("session_id", "sess-1"));
    turn.finish(SpanStatus::Ok);
    let spans = harness.finished_spans();

    let tool = span_by_name(&spans, "execute_tool read_file");
    assert_eq!(tool.span_kind, SpanKind::Internal);
    assert_eq!(
        attr_value(tool, "gen_ai.operation.name").as_deref(),
        Some("execute_tool")
    );
    assert_eq!(
        attr_value(tool, "gen_ai.tool.name").as_deref(),
        Some("read_file")
    );
    assert_eq!(
        attr_value(tool, "gen_ai.conversation.id").as_deref(),
        Some("sess-1")
    );
    assert_eq!(
        attr_value(tool, "error.type").as_deref(),
        Some("tool_error")
    );
    assert_eq!(tool.status, Status::error("tool_error"));

    let turn = span_by_name(&spans, "invoke_agent opencreative");
    assert_eq!(
        attr_value(turn, "gen_ai.operation.name").as_deref(),
        Some("invoke_agent")
    );
    assert_eq!(
        attr_value(turn, "gen_ai.agent.name").as_deref(),
        Some("opencreative")
    );
    assert_eq!(
        attr_value(turn, "gen_ai.conversation.id").as_deref(),
        Some("sess-1")
    );
    harness.shutdown();
}

#[test]
fn keeps_unknown_span_name_and_passthrough_attributes() {
    let harness = otel_harness();
    let custom = harness
        .sink
        .span(SpanSpec::new("custom.operation").with_attribute("foo", "bar"));
    custom.finish(SpanStatus::Ok);
    let spans = harness.finished_spans();
    let custom = span_by_name(&spans, "custom.operation");
    assert_eq!(attr_value(custom, "foo").as_deref(), Some("bar"));
    assert_eq!(attr_value(custom, "gen_ai.operation.name"), None);
    harness.shutdown();
}

fn assert_token_point(metric: &MetricSnapshot, expected: f64) {
    assert_eq!(metric.unit, "{token}");
    let point = &metric.points[0];
    assert_eq!(point.value, expected);
    assert_eq!(
        point
            .attributes
            .get("gen_ai.operation.name")
            .map(String::as_str),
        Some("chat")
    );
    assert_eq!(
        point
            .attributes
            .get("gen_ai.provider.name")
            .map(String::as_str),
        Some(TEST_PROVIDER_NAME)
    );
    assert_eq!(
        point
            .attributes
            .get("gen_ai.token.modality")
            .map(String::as_str),
        Some("text")
    );
    assert_eq!(
        point
            .attributes
            .get("gen_ai.request.model")
            .map(String::as_str),
        Some("gpt-4o")
    );
}

#[test]
fn exports_token_counters_with_genai_attributes() {
    let harness = otel_harness();
    for (metric, value) in [
        ("tokens.input", 120),
        ("tokens.output", 30),
        ("tokens.cache_read", 5),
        ("tokens.cache_write", 7),
    ] {
        harness.sink.counter(metric, value, &[("model", "gpt-4o")]);
    }
    harness.sink.counter("turn.started", 1, &[]);
    harness.meter_provider.force_flush().expect("刷出指标");

    let metrics = metric_snapshots(&harness.metric_exporter);
    assert_token_point(
        find_metric(&metrics, "gen_ai.client.inference.usage.input_tokens"),
        120.0,
    );
    assert_token_point(
        find_metric(&metrics, "gen_ai.client.inference.usage.output_tokens"),
        30.0,
    );
    assert_token_point(
        find_metric(
            &metrics,
            "gen_ai.client.inference.usage.cache_read.input_tokens",
        ),
        5.0,
    );
    assert_token_point(
        find_metric(
            &metrics,
            "gen_ai.client.inference.usage.cache_write.input_tokens",
        ),
        7.0,
    );
    let turn_started = find_metric(&metrics, "turn.started");
    assert_eq!(turn_started.unit, "1");
    assert_eq!(turn_started.points[0].value, 1.0);
    harness.shutdown();
}

fn duration_point(metrics: &[MetricSnapshot], name: &str) -> PointSnapshot {
    let metric = find_metric(metrics, name);
    assert_eq!(metric.unit, "s");
    metric.points[0].clone()
}

#[test]
fn exports_duration_histograms_in_seconds_and_ignores_nan() {
    let harness = otel_harness();
    harness
        .sink
        .histogram_ms("model.latency_ms", 1_500.0, &[("model", "gpt-4o")]);
    harness
        .sink
        .histogram_ms("tool.latency_ms", 250.0, &[("tool", "read_file")]);
    harness.sink.histogram_ms("turn.latency_ms", 3_000.0, &[]);
    harness.sink.histogram_ms("custom.latency_ms", 42.0, &[]);
    harness
        .sink
        .histogram_ms("custom.latency_ms", f64::NAN, &[]);
    harness.meter_provider.force_flush().expect("刷出指标");

    let metrics = metric_snapshots(&harness.metric_exporter);
    let model = duration_point(&metrics, "gen_ai.client.inference.duration");
    assert!((model.value - 1.5).abs() < 1e-9);
    assert_eq!(model.count, 1);
    assert_eq!(model.bounds.len(), 12);
    assert_eq!(
        model
            .attributes
            .get("gen_ai.request.model")
            .map(String::as_str),
        Some("gpt-4o")
    );

    let tool = duration_point(&metrics, "gen_ai.execute_tool.duration");
    assert!((tool.value - 0.25).abs() < 1e-9);
    assert_eq!(
        tool.attributes.get("gen_ai.tool.name").map(String::as_str),
        Some("read_file")
    );

    let turn = duration_point(&metrics, "gen_ai.invoke_agent.duration");
    assert!((turn.value - 3.0).abs() < 1e-9);

    let custom = find_metric(&metrics, "custom.latency_ms");
    assert_eq!(custom.unit, "ms");
    assert!((custom.points[0].value - 42.0).abs() < 1e-9);
    assert_eq!(custom.points[0].count, 1, "NaN 样本必须被忽略");
    harness.shutdown();
}

#[test]
fn telemetry_sink_contract_is_consistent_between_memory_and_otel() {
    let memory = InMemoryTelemetry::new();
    let harness = otel_harness();
    let sinks: [&dyn TelemetrySink; 2] = [&memory, &harness.sink];
    for sink in sinks {
        let ok = sink.span(SpanSpec::new("turn").with_attribute("session_id", "s-1"));
        ok.finish(SpanStatus::Ok);
        let failed = sink.span(SpanSpec::new("tool.execute").with_attribute("tool", "grep"));
        failed.finish(SpanStatus::Error("tool_error".to_owned()));
        sink.counter("tokens.input", 2, &[("model", "m")]);
        sink.counter("tokens.input", 3, &[("model", "m")]);
        sink.histogram_ms("model.latency_ms", 10.0, &[("model", "m")]);
        sink.histogram_ms("model.latency_ms", 20.0, &[("model", "m")]);
    }
    harness.meter_provider.force_flush().expect("刷出指标");

    let snapshot = memory.snapshot();
    assert_eq!(snapshot.spans.len(), 2);
    assert_eq!(snapshot.counter_total("tokens.input"), 5);
    assert_eq!(snapshot.histogram_values("model.latency_ms").len(), 2);

    assert_eq!(harness.finished_spans().len(), 2);
    let metrics = metric_snapshots(&harness.metric_exporter);
    assert_eq!(
        find_metric(&metrics, "gen_ai.client.inference.usage.input_tokens").points[0].value,
        5.0
    );
    let latency = find_metric(&metrics, "gen_ai.client.inference.duration");
    assert_eq!(latency.points[0].count, 2);
    assert!((latency.points[0].value - 0.03).abs() < 1e-9);
    harness.shutdown();
}
