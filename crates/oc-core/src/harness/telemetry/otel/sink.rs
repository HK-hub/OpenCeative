//! OpenTelemetry `TelemetrySink` 适配器：把端口调用映射为 GenAI 语义约定的 span 与指标。

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use opentelemetry::metrics::{Counter, Histogram, Meter};
use opentelemetry::trace::{Span as _, SpanBuilder, SpanKind as SdkSpanKind, Status, Tracer};
use opentelemetry::{Context, Key, KeyValue};
use opentelemetry_sdk::trace::{SdkTracer, Span as SdkSpan};

use super::super::{SpanHandle, SpanSpec, SpanStatus, TelemetrySink};
use super::mapping::{
    ATTR_ERROR_TYPE, OtelMetricPlan, OtelSpanKind, map_counter, map_histogram_ms, map_span,
    sanitize_error_type,
};

const COUNTER_DESCRIPTION: &str = "OpenCreative counter";
const HISTOGRAM_DESCRIPTION: &str = "OpenCreative histogram";

/// 基于 OpenTelemetry SDK 的遥测接收器。
///
/// 只使用注入的 `SdkTracer`/`SdkMeter`，不安装全局 provider；instrument 按内部
/// 指标名缓存（映射后的名称与单位在首次创建时确定）。
pub struct OtelTelemetry {
    tracer: SdkTracer,
    meter: Meter,
    provider_name: String,
    counters: Mutex<HashMap<&'static str, Counter<u64>>>,
    histograms: Mutex<HashMap<&'static str, Histogram<f64>>>,
}

impl OtelTelemetry {
    /// 使用已创建的 tracer/meter 与 `gen_ai.provider.name` 值构造适配器。
    pub fn new(tracer: SdkTracer, meter: Meter, provider_name: impl Into<String>) -> Self {
        Self {
            tracer,
            meter,
            provider_name: provider_name.into(),
            counters: Mutex::new(HashMap::new()),
            histograms: Mutex::new(HashMap::new()),
        }
    }

    /// 返回当前配置的 `gen_ai.provider.name` 值。
    pub fn provider_name(&self) -> &str {
        &self.provider_name
    }

    fn counter_instrument(&self, metric: &'static str, plan: &OtelMetricPlan) -> Counter<u64> {
        let mut cache = self.counters.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(counter) = cache.get(metric) {
            return counter.clone();
        }
        let counter = self
            .meter
            .u64_counter(plan.name)
            .with_unit(plan.unit)
            .with_description(COUNTER_DESCRIPTION)
            .build();
        cache.insert(metric, counter.clone());
        counter
    }

    fn histogram_instrument(&self, metric: &'static str, plan: &OtelMetricPlan) -> Histogram<f64> {
        let mut cache = self
            .histograms
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(histogram) = cache.get(metric) {
            return histogram.clone();
        }
        let mut builder = self
            .meter
            .f64_histogram(plan.name)
            .with_unit(plan.unit)
            .with_description(HISTOGRAM_DESCRIPTION);
        if let Some(boundaries) = plan.boundaries {
            builder = builder.with_boundaries(boundaries.to_vec());
        }
        let histogram = builder.build();
        cache.insert(metric, histogram.clone());
        histogram
    }
}

impl TelemetrySink for OtelTelemetry {
    fn span(&self, spec: SpanSpec) -> Box<dyn SpanHandle> {
        let plan = map_span(&spec, &self.provider_name);
        let kind = match plan.kind {
            OtelSpanKind::Client => SdkSpanKind::Client,
            OtelSpanKind::Internal => SdkSpanKind::Internal,
        };
        let attributes = to_key_values(&plan.attributes);
        let builder = SpanBuilder::from_name(plan.name)
            .with_kind(kind)
            .with_attributes(attributes);
        let span = self.tracer.build_with_context(builder, &Context::current());
        Box::new(OtelSpanHandle { span })
    }

    fn counter(&self, metric: &'static str, value: u64, attributes: &[(&str, &str)]) {
        let plan = map_counter(metric, attributes, &self.provider_name);
        let instrument = self.counter_instrument(metric, &plan);
        let attributes = to_key_values(&plan.attributes);
        instrument.add(value, &attributes);
    }

    fn histogram_ms(&self, metric: &'static str, value_ms: f64, attributes: &[(&str, &str)]) {
        if !value_ms.is_finite() || value_ms < 0.0 {
            return;
        }
        let plan = map_histogram_ms(metric, attributes, &self.provider_name);
        let instrument = self.histogram_instrument(metric, &plan);
        let attributes = to_key_values(&plan.attributes);
        instrument.record(value_ms * plan.scale, &attributes);
    }
}

struct OtelSpanHandle {
    span: SdkSpan,
}

impl SpanHandle for OtelSpanHandle {
    fn finish(mut self: Box<Self>, status: SpanStatus) {
        match status {
            SpanStatus::Ok => self.span.set_status(Status::Ok),
            SpanStatus::Error(code) => {
                let error_type = sanitize_error_type(&code);
                self.span
                    .set_attribute(KeyValue::new(ATTR_ERROR_TYPE, error_type.clone()));
                self.span.set_status(Status::error(error_type));
            }
        }
        self.span.end();
    }
}

fn to_key_values(attributes: &[(String, String)]) -> Vec<KeyValue> {
    attributes
        .iter()
        .map(|(key, value)| KeyValue::new(Key::from(key.clone()), value.clone()))
        .collect()
}
