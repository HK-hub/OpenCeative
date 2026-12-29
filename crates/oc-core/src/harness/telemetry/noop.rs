//! 无操作遥测实现：无需观测的最小组合使用。

use super::{SpanHandle, SpanSpec, SpanStatus, TelemetrySink};

/// 不记录任何数据的遥测实现，用于无需观测的最小组合。
#[derive(Debug, Default)]
pub struct NoopTelemetry;

impl TelemetrySink for NoopTelemetry {
    fn span(&self, _spec: SpanSpec) -> Box<dyn SpanHandle> {
        Box::new(NoopSpan)
    }

    fn counter(&self, _metric: &'static str, _value: u64, _attributes: &[(&str, &str)]) {}

    fn histogram_ms(&self, _metric: &'static str, _value_ms: f64, _attributes: &[(&str, &str)]) {}
}

struct NoopSpan;

impl SpanHandle for NoopSpan {
    fn finish(self: Box<Self>, _status: SpanStatus) {}
}
