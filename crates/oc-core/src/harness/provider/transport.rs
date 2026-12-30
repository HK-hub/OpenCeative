//! HTTP 传输端口与 reqwest 适配器。
//!
//! 协议适配器只依赖 [`HttpTransport`]，因此单测可注入录制/回放传输，
//! 生产使用 [`ReqwestTransport`] 完成连接池、超时与取消传播。

use std::collections::BTreeMap;
use std::pin::Pin;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use reqwest::Method;
use serde_json::Value;

use crate::harness::execution::CancelToken;
use crate::harness::provider::{ProviderError, ProviderFuture};

const PROVIDER_ERROR_BODY_LIMIT: usize = 2_048;
const RETRY_AFTER_HEADER: &str = "retry-after";
const RETRY_AFTER_MS_HEADER: &str = "x-ms-retry-after-ms";
const MILLIS_PER_SECOND: u64 = 1_000;
const NANOS_PER_MILLI: u128 = 1_000_000;
const CONTEXT_OVERFLOW_MARKERS: [&str; 13] = [
    "context length",
    "context_length_exceeded",
    "context window",
    "context_window_exceeded",
    "context limit",
    "maximum context",
    "max context",
    "maximum prompt length",
    "max prompt length",
    "input is too long",
    "input too long",
    "prompt is too long",
    "prompt too long",
];
const REDUCE_LENGTH_MARKER: &str = "reduce the length";
const REDUCE_LENGTH_SUBJECTS: [&str; 4] = ["message", "messages", "input", "prompt"];
const USAGE_LIMIT_MARKERS: [&str; 6] = [
    "usage limit",
    "usage_limit",
    "insufficient_quota",
    "quota exceeded",
    "credit balance",
    "billing hard limit",
];
const TOKEN_SUBJECT_MARKERS: [&str; 8] = [
    "input token",
    "input length",
    "prompt token",
    "prompt length",
    "message token",
    "messages token",
    "request token",
    "total token",
];
const LIMIT_MARKERS: [&str; 8] = [
    "model limit",
    "model's limit",
    "maximum allowed",
    "max allowed",
    "maximum number of tokens",
    "token limit",
    "tokens limit",
    "context limit",
];
const OVERFLOW_MARKERS: [&str; 4] = ["exceed", "too long", "too large", "over the limit"];

/// 响应体字节流。
pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, TransportError>> + Send>>;

/// HTTP 传输错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("HTTP 传输错误：{0}")]
pub struct TransportError(String);

impl TransportError {
    /// 使用诊断消息创建错误。
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// 返回错误消息。
    pub fn message(&self) -> &str {
        &self.0
    }
}

/// 一次 HTTP 请求。
#[derive(Debug, Clone)]
pub struct TransportRequest {
    /// HTTP 方法。
    pub method: String,
    /// 完整 URL。
    pub url: String,
    /// 请求头。
    pub headers: BTreeMap<String, String>,
    /// JSON 请求体。
    pub body: Option<Value>,
    /// 可选总超时毫秒数。
    pub timeout_ms: Option<u64>,
}

/// 一次 HTTP 响应。
pub struct TransportResponse {
    /// HTTP 状态码。
    pub status: u16,
    /// 小写响应头。
    pub headers: BTreeMap<String, String>,
    /// 流式响应体。
    pub body: ByteStream,
}

/// HTTP 传输端口。
pub trait HttpTransport: Send + Sync {
    /// 发送请求并返回流式响应。
    fn send(
        &self,
        request: TransportRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>>;
}

/// 基于 reqwest 的传输实现。
pub struct ReqwestTransport {
    client: reqwest::Client,
}

impl ReqwestTransport {
    /// 创建默认客户端。
    pub fn new() -> Result<Self, TransportError> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|error| TransportError::new(error.to_string()))?;
        Ok(Self { client })
    }

    /// 使用外部客户端创建传输实现（便于测试注入代理/证书）。
    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl HttpTransport for ReqwestTransport {
    fn send(
        &self,
        request: TransportRequest,
        mut cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
        Box::pin(async move {
            let method = Method::from_bytes(request.method.as_bytes())
                .map_err(|error| TransportError::new(error.to_string()))?;
            let mut builder = self.client.request(method, &request.url);
            for (key, value) in &request.headers {
                builder = builder.header(key, value);
            }
            if let Some(body) = &request.body {
                builder = builder.json(body);
            }
            if let Some(timeout_ms) = request.timeout_ms {
                builder = builder.timeout(Duration::from_millis(timeout_ms));
            }
            let send = async move {
                let response = builder
                    .send()
                    .await
                    .map_err(|error| TransportError::new(error.to_string()))?;
                let status = response.status().as_u16();
                let headers = response
                    .headers()
                    .iter()
                    .filter_map(|(name, value)| {
                        value
                            .to_str()
                            .ok()
                            .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
                    })
                    .collect();
                let body = response
                    .bytes_stream()
                    .map(|chunk| chunk.map_err(|error| TransportError::new(error.to_string())));
                Ok(TransportResponse {
                    status,
                    headers,
                    body: Box::pin(body) as ByteStream,
                })
            };
            tokio::select! {
                _ = cancel.changed() => Err(TransportError::new("HTTP 请求已取消")),
                result = send => result,
            }
        })
    }
}

/// 发送 JSON POST 请求，并把非 2xx 响应分类为 [`ProviderError`]。
pub(crate) async fn send_json(
    transport: &dyn HttpTransport,
    url: &str,
    headers: Vec<(String, String)>,
    body: &Value,
    cancel: CancelToken,
) -> Result<TransportResponse, ProviderError> {
    let request = TransportRequest {
        method: "POST".to_owned(),
        url: url.to_owned(),
        headers: headers.into_iter().collect(),
        body: Some(body.clone()),
        timeout_ms: None,
    };
    let response = transport
        .send(request, cancel)
        .await
        .map_err(|error| ProviderError::Http(error.message().to_owned()))?;
    if !(200..300).contains(&response.status) {
        let retry_after_ms = retry_after_ms_from_headers(&response.headers, SystemTime::now());
        let message = collect_limited_text(response.body, PROVIDER_ERROR_BODY_LIMIT).await;
        return Err(classify_http_status(
            response.status,
            retry_after_ms,
            message,
        ));
    }
    Ok(response)
}

/// 拼接 base URL 与路径，避免重复或缺失斜杠。
pub(crate) fn join_url(base: &str, path: &str) -> String {
    let base = base.trim_end_matches('/');
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

pub(crate) async fn collect_limited_text(mut body: ByteStream, limit: usize) -> String {
    let mut bytes = Vec::new();
    while let Some(chunk) = body.next().await {
        let Ok(chunk) = chunk else {
            break;
        };
        let remaining = limit.saturating_sub(bytes.len());
        if remaining == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
        if bytes.len() >= limit {
            break;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(crate) fn retry_after_ms_from_headers(
    headers: &BTreeMap<String, String>,
    now: SystemTime,
) -> Option<u64> {
    if let Some(milliseconds) = headers
        .get(RETRY_AFTER_MS_HEADER)
        .and_then(|value| value.trim().parse::<u64>().ok())
    {
        return Some(milliseconds);
    }
    headers
        .get(RETRY_AFTER_HEADER)
        .and_then(|value| parse_retry_after_ms(value, now))
}

pub(crate) fn parse_retry_after_ms(value: &str, now: SystemTime) -> Option<u64> {
    let trimmed = value.trim();
    if let Ok(seconds) = trimmed.parse::<u64>() {
        return Some(seconds.saturating_mul(MILLIS_PER_SECOND));
    }
    let target = httpdate::parse_http_date(trimmed).ok()?;
    let duration = target.duration_since(now).ok()?;
    Some(duration_to_millis_ceil(duration))
}

fn duration_to_millis_ceil(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos().div_ceil(NANOS_PER_MILLI)).unwrap_or(u64::MAX)
}

pub(crate) fn classify_http_status(
    status: u16,
    retry_after_ms: Option<u64>,
    message: String,
) -> ProviderError {
    match status {
        401 | 403 => ProviderError::Auth(message),
        402 => ProviderError::UsageLimited(message),
        429 if is_usage_limited(&message) => ProviderError::UsageLimited(message),
        429 => ProviderError::RateLimited { retry_after_ms },
        529 => ProviderError::Overloaded {
            retry_after_ms,
            attempts: 0,
        },
        408 | 504 => ProviderError::Timeout(message),
        400 | 422 if is_context_overflow(&message) => ProviderError::ContextOverflow(message),
        400 | 422 => ProviderError::InvalidRequest(message),
        _ => ProviderError::HttpStatus { status, message },
    }
}

pub(crate) fn is_usage_limited(message: &str) -> bool {
    let lower = message.to_lowercase();
    USAGE_LIMIT_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
}

pub(crate) fn is_context_overflow(message: &str) -> bool {
    let lower = message.to_lowercase();
    if CONTEXT_OVERFLOW_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
    {
        return true;
    }
    if lower.contains(REDUCE_LENGTH_MARKER)
        && REDUCE_LENGTH_SUBJECTS
            .iter()
            .any(|subject| lower.contains(subject))
    {
        return true;
    }
    // 部分厂商不直接说 context，只报告“输入 token 超过允许上限”；三段同时
    // 命中才判定，避免把普通参数错误误分类为上下文超限。
    let mentions_tokens = TOKEN_SUBJECT_MARKERS
        .iter()
        .any(|marker| lower.contains(marker));
    let mentions_limit = LIMIT_MARKERS.iter().any(|marker| lower.contains(marker));
    let mentions_overflow = OVERFLOW_MARKERS.iter().any(|marker| lower.contains(marker));
    mentions_tokens && mentions_limit && mentions_overflow
}

/// 把 JSON 序列化为 [`Value`]，失败时转为协议错误。
pub(crate) fn request_body<T: serde::Serialize>(value: &T) -> Result<Value, ProviderError> {
    serde_json::to_value(value)
        .map_err(|error| ProviderError::Protocol(format!("请求体序列化失败：{error}")))
}
