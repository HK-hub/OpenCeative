//! 内存遥测实现：单测、诊断与本地回放使用。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use super::{SpanAttributes, SpanHandle, SpanSpec, SpanStatus, TelemetrySink};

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
        let data = self.data.lock().unwrap_or_else(PoisonError::into_inner);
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
        let mut data = self.data.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = data.counters.entry((metric.to_owned(), attrs)).or_insert(0);
        *entry = entry.saturating_add(value);
    }

    fn histogram_ms(&self, metric: &'static str, value_ms: f64, attributes: &[(&str, &str)]) {
        let mut data = self.data.lock().unwrap_or_else(PoisonError::into_inner);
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
        let mut data = self.data.lock().unwrap_or_else(PoisonError::into_inner);
        data.spans.push(FinishedSpan {
            name: self.spec.name,
            attributes: self.spec.attributes.clone(),
            duration_ms,
            status,
        });
    }
}

pub(super) fn attributes_to_map(attributes: &[(&str, &str)]) -> SpanAttributes {
    attributes
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}
