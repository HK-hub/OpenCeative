//! 遥测端口与内存实现。
//!
//! 领域与运行时只依赖 [`TelemetrySink`]；测试使用 [`InMemoryTelemetry`]
//! 断言 span、计数器和延迟样本，生产可替换为 OTel 适配器。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// span 属性集合；键值均为字符串，值由调用方负责脱敏。
pub type SpanAttributes = BTreeMap<String, String>;

/// span 结束状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpanStatus {
    /// 正常完成。
    Ok,
    /// 以错误结束；内容必须为稳定错误码，不得包含密钥。
    Error(String),
}

/// 一次 span 的创建参数。
#[derive(Debug, Clone)]
pub struct SpanSpec {
    /// span 名称，例如 `turn`、`model_call`、`tool.execute`。
    pub name: &'static str,
    /// span 属性。
    pub attributes: SpanAttributes,
}

impl SpanSpec {
    /// 创建无属性的 span 规格。
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            attributes: SpanAttributes::new(),
        }
    }

    /// 追加一个字符串属性并返回自身，便于链式构造。
    pub fn with_attribute(mut self, key: &str, value: impl Into<String>) -> Self {
        self.attributes.insert(key.to_owned(), value.into());
        self
    }
}

/// 活跃 span 句柄；`finish` 消费句柄以记录耗时与状态。
pub trait SpanHandle: Send {
    /// 结束 span 并上报状态。
    fn finish(self: Box<Self>, status: SpanStatus);
}

/// 遥测端口；运行时通过它上报 span、计数器与毫秒直方图。
pub trait TelemetrySink: Send + Sync {
    /// 开始一个 span。
    fn span(&self, spec: SpanSpec) -> Box<dyn SpanHandle>;
    /// 累加计数器。
    fn counter(&self, metric: &'static str, value: u64, attributes: &[(&str, &str)]);
    /// 记录毫秒级延迟样本。
    fn histogram_ms(&self, metric: &'static str, value_ms: f64, attributes: &[(&str, &str)]);
}

/// 已结束的 span 快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedSpan {
    /// span 名称。
    pub name: &'static str,
    /// span 属性。
    pub attributes: SpanAttributes,
    /// 耗时（毫秒）。
    pub duration_ms: u64,
    /// 结束状态。
    pub status: SpanStatus,
}

/// 一条直方图样本。
#[derive(Debug, Clone, PartialEq)]
pub struct HistogramSample {
    /// 指标名。
    pub metric: &'static str,
    /// 样本值。
    pub value_ms: f64,
    /// 指标属性。
    pub attributes: SpanAttributes,
}

/// 内存遥测聚合结果。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TelemetrySnapshot {
    /// 已结束 span。
    pub spans: Vec<FinishedSpan>,
    /// 计数器聚合，键为 `(指标名, 属性)`。
    pub counters: BTreeMap<(String, SpanAttributes), u64>,
    /// 延迟样本。
    pub histograms: Vec<HistogramSample>,
}

impl TelemetrySnapshot {
    /// 返回指定指标在所有属性维度上的计数总和。
    pub fn counter_total(&self, metric: &str) -> u64 {
        self.counters
            .iter()
            .filter(|((key, _), _)| key == metric)
            .map(|(_, value)| *value)
            .sum()
    }

    /// 返回指定指标的全部延迟样本值。
    pub fn histogram_values(&self, metric: &str) -> Vec<f64> {
        self.histograms
            .iter()
            .filter(|sample| sample.metric == metric)
            .map(|sample| sample.value_ms)
            .collect()
    }
}

#[derive(Default)]
struct TelemetryData {
    spans: Vec<FinishedSpan>,
    counters: BTreeMap<(String, SpanAttributes), u64>,
    histograms: Vec<HistogramSample>,
}

/// 内存遥测实现；用于单测、诊断与本地回放。
#[derive(Default)]
pub struct InMemoryTelemetry {
    data: Arc<Mutex<TelemetryData>>,
}

impl InMemoryTelemetry {
    /// 创建空遥测实例。
    pub fn new() -> Self {
        Self::default()
    }

    /// 返回当前聚合快照。
    pub fn snapshot(&self) -> TelemetrySnapshot {
        let data = self
            .data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        TelemetrySnapshot {
            spans: data.spans.clone(),
            counters: data.counters.clone(),
            histograms: data.histograms.clone(),
        }
    }
}

impl TelemetrySink for InMemoryTelemetry {
    fn span(&self, spec: SpanSpec) -> Box<dyn SpanHandle> {
        Box::new(ManagedSpan {
            spec,
            started: Instant::now(),
            data: Arc::clone(&self.data),
        })
    }

    fn counter(&self, metric: &'static str, value: u64, attributes: &[(&str, &str)]) {
        let attrs = attributes_to_map(attributes);
        let mut data = self
            .data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = data.counters.entry((metric.to_owned(), attrs)).or_insert(0);
        *entry = entry.saturating_add(value);
    }

    fn histogram_ms(&self, metric: &'static str, value_ms: f64, attributes: &[(&str, &str)]) {
        let mut data = self
            .data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        data.histograms.push(HistogramSample {
            metric,
            value_ms,
            attributes: attributes_to_map(attributes),
        });
    }
}

struct ManagedSpan {
    spec: SpanSpec,
    started: Instant,
    data: Arc<Mutex<TelemetryData>>,
}

impl SpanHandle for ManagedSpan {
    fn finish(self: Box<Self>, status: SpanStatus) {
        let duration_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut data = self
            .data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        data.spans.push(FinishedSpan {
            name: self.spec.name,
            attributes: self.spec.attributes.clone(),
            duration_ms,
            status,
        });
    }
}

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

fn attributes_to_map(attributes: &[(&str, &str)]) -> SpanAttributes {
    attributes
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{InMemoryTelemetry, SpanSpec, SpanStatus, TelemetrySink};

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
}
