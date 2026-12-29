//! OTel 集成测试共享夹具：SDK 内存 exporter、指标快照与本地 OTLP mock 收集器。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use oc_core::harness::telemetry::OtelTelemetry;
use opentelemetry::KeyValue;
use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider, SpanData};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// 测试用 `gen_ai.provider.name`。
pub const TEST_PROVIDER_NAME: &str = "openai";

/// 基于 SDK 内存 exporter 的 OTel 测试夹具。
pub struct OtelHarness {
    /// 被测适配器。
    pub sink: OtelTelemetry,
    /// span 内存 exporter。
    pub span_exporter: InMemorySpanExporter,
    /// tracer provider（关闭用）。
    pub tracer_provider: SdkTracerProvider,
    /// meter provider（刷出/关闭用）。
    pub meter_provider: SdkMeterProvider,
    /// 指标内存 exporter。
    pub metric_exporter: InMemoryMetricExporter,
}

/// 构造使用内存 exporter 的 OTel 适配器夹具。
pub fn otel_harness() -> OtelHarness {
    use opentelemetry::metrics::MeterProvider as _;
    use opentelemetry::trace::TracerProvider as _;

    let span_exporter = InMemorySpanExporter::default();
    let tracer_provider = SdkTracerProvider::builder()
        .with_simple_exporter(span_exporter.clone())
        .build();
    let metric_exporter = InMemoryMetricExporter::default();
    let reader = PeriodicReader::builder(metric_exporter.clone()).build();
    let meter_provider = SdkMeterProvider::builder().with_reader(reader).build();
    let sink = OtelTelemetry::new(
        tracer_provider.tracer("telemetry-test"),
        meter_provider.meter("telemetry-test"),
        TEST_PROVIDER_NAME,
    );
    OtelHarness {
        sink,
        span_exporter,
        tracer_provider,
        meter_provider,
        metric_exporter,
    }
}

impl OtelHarness {
    /// 刷出并返回全部已结束 span。
    pub fn finished_spans(&self) -> Vec<SpanData> {
        self.tracer_provider.force_flush().expect("刷出 span");
        self.span_exporter.get_finished_spans().expect("读取 span")
    }

    /// 关闭 provider，收尾后台导出线程。
    pub fn shutdown(&self) {
        let _ = self.meter_provider.shutdown();
        let _ = self.tracer_provider.shutdown();
    }
}

/// 单个指标数据点快照。
#[derive(Debug, Clone, Default)]
pub struct PointSnapshot {
    /// 数据点属性。
    pub attributes: BTreeMap<String, String>,
    /// Sum 值或 Histogram 之和。
    pub value: f64,
    /// Histogram 样本数。
    pub count: u64,
    /// Histogram 桶边界。
    pub bounds: Vec<f64>,
}

/// 指标快照。
#[derive(Debug, Clone)]
pub struct MetricSnapshot {
    /// 指标名。
    pub name: String,
    /// 指标单位。
    pub unit: String,
    /// 数据点。
    pub points: Vec<PointSnapshot>,
}

fn attr_map<'a>(attributes: impl IntoIterator<Item = &'a KeyValue>) -> BTreeMap<String, String> {
    attributes
        .into_iter()
        .map(|kv| (kv.key.as_str().to_owned(), kv.value.as_str().into_owned()))
        .collect()
}

/// 读取并展平指标 exporter 的全部已刷出数据。
pub fn metric_snapshots(exporter: &InMemoryMetricExporter) -> Vec<MetricSnapshot> {
    let batches = exporter.get_finished_metrics().expect("读取指标");
    let mut snapshots = Vec::new();
    for batch in &batches {
        for scope in batch.scope_metrics() {
            for metric in scope.metrics() {
                snapshots.push(snapshot_metric(metric));
            }
        }
    }
    snapshots
}

fn snapshot_metric(metric: &opentelemetry_sdk::metrics::data::Metric) -> MetricSnapshot {
    let mut points = Vec::new();
    match metric.data() {
        AggregatedMetrics::U64(MetricData::Sum(sum)) => {
            for point in sum.data_points() {
                points.push(PointSnapshot {
                    attributes: attr_map(point.attributes()),
                    value: point.value() as f64,
                    count: 1,
                    bounds: Vec::new(),
                });
            }
        }
        AggregatedMetrics::F64(MetricData::Histogram(histogram)) => {
            for point in histogram.data_points() {
                points.push(PointSnapshot {
                    attributes: attr_map(point.attributes()),
                    value: point.sum(),
                    count: point.count(),
                    bounds: point.bounds().collect(),
                });
            }
        }
        _ => {}
    }
    MetricSnapshot {
        name: metric.name().to_owned(),
        unit: metric.unit().to_owned(),
        points,
    }
}

/// 按名称查找指标，缺失时带实际名称列表失败。
pub fn find_metric<'a>(metrics: &'a [MetricSnapshot], name: &str) -> &'a MetricSnapshot {
    metrics
        .iter()
        .find(|metric| metric.name == name)
        .unwrap_or_else(|| {
            let names: Vec<&str> = metrics.iter().map(|m| m.name.as_str()).collect();
            panic!("缺少指标 {name}，实际：{names:?}")
        })
}

/// 读取 span 字符串属性。
pub fn attr_value(span: &SpanData, key: &str) -> Option<String> {
    span.attributes
        .iter()
        .find(|kv| kv.key.as_str() == key)
        .map(|kv| kv.value.as_str().into_owned())
}

/// 按名称查找 span。
pub fn span_by_name<'a>(spans: &'a [SpanData], name: &str) -> &'a SpanData {
    spans
        .iter()
        .find(|span| span.name == name)
        .unwrap_or_else(|| panic!("缺少 span {name}"))
}

/// 本地最小 OTLP/HTTP mock 收集器（记录首行请求行并返回 200）。
pub struct MockCollector {
    /// 提供给被测配置的 OTLP 基础端点。
    pub endpoint: String,
    /// 已收到的请求行。
    pub requests: Arc<Mutex<Vec<String>>>,
    /// 接受连接的后台任务。
    pub task: tokio::task::JoinHandle<()>,
}

impl MockCollector {
    /// 终止监听并返回已记录的请求行。
    pub fn finish(self) -> Vec<String> {
        self.task.abort();
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        requests.clone()
    }
}

/// 启动本地 OTLP/HTTP mock 收集器。
pub async fn spawn_mock_collector() -> MockCollector {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("绑定 OTLP mock 端口");
    let endpoint = format!("http://{}", listener.local_addr().expect("本地地址"));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&requests);
    let task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let recorder = Arc::clone(&recorder);
            tokio::spawn(async move {
                let head = read_request_head(&mut stream).await;
                let first_line = head.lines().next().unwrap_or_default().to_owned();
                recorder
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(first_line);
                let response = "HTTP/1.1 200 OK\r\ncontent-type: application/x-protobuf\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    MockCollector {
        endpoint,
        requests,
        task,
    }
}

async fn read_request_head(stream: &mut tokio::net::TcpStream) -> String {
    let mut buffer = vec![0_u8; 16 * 1024];
    let mut total = 0;
    loop {
        let read = stream.read(&mut buffer[total..]).await.unwrap_or(0);
        if read == 0 {
            break;
        }
        total += read;
        let text = String::from_utf8_lossy(&buffer[..total]).into_owned();
        if text.contains("\r\n\r\n") {
            return text;
        }
    }
    String::new()
}
