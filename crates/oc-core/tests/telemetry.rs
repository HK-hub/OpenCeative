//! 遥测内存实现测试：span、计数器与延迟样本聚合。

use oc_core::harness::telemetry::{InMemoryTelemetry, SpanSpec, SpanStatus, TelemetrySink};

#[test]
fn in_memory_telemetry_aggregates_spans_counters_and_histograms() {
    let telemetry = InMemoryTelemetry::new();
    let span = telemetry.span(SpanSpec::new("turn").with_attribute("model", "mock"));
    span.finish(SpanStatus::Ok);
    telemetry.counter("tool.calls", 1, &[("tool", "read_file")]);
    telemetry.counter("tool.calls", 2, &[("tool", "read_file")]);
    telemetry.histogram_ms("turn.latency", 12.5, &[]);

    let snapshot = telemetry.snapshot();
    assert_eq!(snapshot.spans.len(), 1);
    assert_eq!(snapshot.counter_total("tool.calls"), 3);
    assert_eq!(snapshot.histogram_values("turn.latency"), vec![12.5]);
}
