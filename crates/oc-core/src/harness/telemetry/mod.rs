//! 遥测端口与适配器：内存实现、无操作实现与 OpenTelemetry 适配器。
//!
//! 领域与运行时只依赖 [`TelemetrySink`]；测试使用 [`InMemoryTelemetry`]
//! 断言 span、计数器和延迟样本，生产可启用 [`OtelTelemetry`] 导出到
//! OTLP Collector（默认关闭）。端口只承载低基数元数据，不包含消息正文、
//! 工具参数或凭据。

mod in_memory;
mod noop;
pub mod otel;

use std::collections::BTreeMap;

pub use in_memory::{FinishedSpan, HistogramSample, InMemoryTelemetry, TelemetrySnapshot};
pub use noop::NoopTelemetry;
pub use otel::{
    OtelError, OtelGuard, OtelSettings, OtelSettingsError, OtelTelemetry, TelemetrySetup,
    build_telemetry, resolve_headers, validate_headers,
};

/// span/指标属性键：会话标识；OTel 适配器映射为 `gen_ai.conversation.id`。
pub const ATTR_SESSION_ID: &str = "session_id";
/// span/指标属性键：模型标识；OTel 适配器映射为 `gen_ai.request.model`。
pub const ATTR_MODEL: &str = "model";
/// span/指标属性键：工具名称；OTel 适配器映射为 `gen_ai.tool.name`。
pub const ATTR_TOOL: &str = "tool";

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
    /// span 名称，例如 `turn`、`model.call`、`tool.execute`。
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
