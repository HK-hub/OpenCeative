//! HTTP 传输故障注入装饰器：状态码、响应头、损坏/超大 SSE 与截断流。

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::stream;

use oc_core::harness::{
    ByteStream, CancelToken, HttpTransport, ProviderFuture, TransportError, TransportRequest,
    TransportResponse,
};

use crate::injector::{FaultInjector, Trigger};

/// `Content-Type` 响应头名。
const CONTENT_TYPE_HEADER: &str = "content-type";
/// JSON 响应 `Content-Type` 值。
const JSON_CONTENT_TYPE: &str = "application/json";
/// SSE 响应 `Content-Type` 值。
const SSE_CONTENT_TYPE: &str = "text/event-stream";
/// 传输挂起被取消时返回的错误消息。
const HANG_CANCELLED_MESSAGE: &str = "注入的传输挂起已取消";

/// 传输故障脚本。
#[derive(Debug, Clone)]
pub enum TransportFault {
    /// 发送阶段直接失败（连接拒绝、超时等）。
    Error(String),
    /// 返回固定 HTTP 状态、响应头与完整字节体（可构造 429/503、损坏 SSE、超大 SSE）。
    Response {
        /// HTTP 状态码。
        status: u16,
        /// 响应头键值对（键使用小写）。
        headers: Vec<(String, String)>,
        /// 响应体原始字节。
        body: Vec<u8>,
    },
    /// 依次返回若干成功字节块，然后返回一次传输错误（模拟流中断）。
    AbortBody {
        /// 错误前依次返回的字节块。
        chunks: Vec<Vec<u8>>,
        /// 流中断错误消息。
        message: String,
    },
    /// 挂起直到取消信号置位。
    Hang,
}

impl TransportFault {
    /// 连接拒绝或网络错误。
    #[must_use]
    pub fn connection_error(message: impl Into<String>) -> Self {
        Self::Error(message.into())
    }

    /// 返回 JSON 错误响应（如 503）。
    #[must_use]
    pub fn json(status: u16, body: impl Into<String>) -> Self {
        Self::Response {
            status,
            headers: vec![(CONTENT_TYPE_HEADER.to_owned(), JSON_CONTENT_TYPE.to_owned())],
            body: body.into().into_bytes(),
        }
    }

    /// 返回带自定义响应头的 JSON 响应（如 429 + Retry-After）。
    #[must_use]
    pub fn json_with_headers(
        status: u16,
        mut headers: Vec<(String, String)>,
        body: impl Into<String>,
    ) -> Self {
        headers.push((CONTENT_TYPE_HEADER.to_owned(), JSON_CONTENT_TYPE.to_owned()));
        Self::Response {
            status,
            headers,
            body: body.into().into_bytes(),
        }
    }

    /// 返回 200 `text/event-stream` 原始 SSE 字节体。
    #[must_use]
    pub fn sse(body: impl Into<Vec<u8>>) -> Self {
        Self::Response {
            status: 200,
            headers: vec![(CONTENT_TYPE_HEADER.to_owned(), SSE_CONTENT_TYPE.to_owned())],
            body: body.into(),
        }
    }

    /// 截断流：依次返回给定字节块后追加一次传输错误。
    #[must_use]
    pub fn abort_body(chunks: Vec<Vec<u8>>, message: impl Into<String>) -> Self {
        Self::AbortBody {
            chunks,
            message: message.into(),
        }
    }
}

/// 包装任意 [`HttpTransport`] 并按触发规则注入故障。
pub struct FaultInjectingTransport {
    inner: Arc<dyn HttpTransport>,
    injector: FaultInjector,
    fault: TransportFault,
}

impl FaultInjectingTransport {
    /// 使用内部传输、触发规则与故障脚本创建装饰器。
    #[must_use]
    pub fn new(inner: Arc<dyn HttpTransport>, trigger: Trigger, fault: TransportFault) -> Self {
        Self {
            inner,
            injector: FaultInjector::new(trigger),
            fault,
        }
    }

    /// 返回故障门控（调用与注入计数）。
    #[must_use]
    pub fn injector(&self) -> &FaultInjector {
        &self.injector
    }
}

impl HttpTransport for FaultInjectingTransport {
    fn send(
        &self,
        request: TransportRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
        Box::pin(async move {
            if !self.injector.should_inject() {
                return self.inner.send(request, cancel).await;
            }
            match &self.fault {
                TransportFault::Error(message) => Err(TransportError::new(message.clone())),
                TransportFault::Response {
                    status,
                    headers,
                    body,
                } => {
                    let headers: BTreeMap<String, String> = headers.iter().cloned().collect();
                    let body: ByteStream = Box::pin(stream::iter([Ok(Bytes::from(body.clone()))]));
                    Ok(TransportResponse {
                        status: *status,
                        headers,
                        body,
                    })
                }
                TransportFault::AbortBody { chunks, message } => {
                    let mut items: Vec<Result<Bytes, TransportError>> = chunks
                        .iter()
                        .map(|chunk| Ok(Bytes::from(chunk.clone())))
                        .collect();
                    items.push(Err(TransportError::new(message.clone())));
                    let body: ByteStream = Box::pin(stream::iter(items));
                    Ok(TransportResponse {
                        status: 200,
                        headers: sse_headers(),
                        body,
                    })
                }
                TransportFault::Hang => {
                    let already_cancelled = *cancel.borrow();
                    let mut cancel = cancel;
                    if !already_cancelled {
                        let _ = cancel.wait_for(|cancelled| *cancelled).await;
                    }
                    Err(TransportError::new(HANG_CANCELLED_MESSAGE))
                }
            }
        })
    }
}

fn sse_headers() -> BTreeMap<String, String> {
    BTreeMap::from([(CONTENT_TYPE_HEADER.to_owned(), SSE_CONTENT_TYPE.to_owned())])
}
