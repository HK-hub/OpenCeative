//! 最小 Streamable HTTP mock 服务器与请求记录。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::constants::{WAIT_ATTEMPTS, WAIT_INTERVAL};

/// 单条 HTTP 请求的观测记录。
#[derive(Debug, Clone)]
pub struct HttpRequestRecord {
    /// HTTP 方法（GET/POST/DELETE）。
    pub method: String,
    /// 请求路径。
    pub path: String,
    /// 小写化后的请求头。
    pub headers: BTreeMap<String, String>,
    /// JSON 请求体（空体或非 JSON 时为 `None`）。
    pub body: Option<Value>,
}

impl HttpRequestRecord {
    /// 读取指定请求头（大小写不敏感）。
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// 读取 JSON-RPC 请求体的 `method` 字段。
    pub fn rpc_method(&self) -> Option<&str> {
        self.body
            .as_ref()
            .and_then(|body| body.get("method"))
            .and_then(Value::as_str)
    }
}

/// 最小 HTTP mock 响应。
#[derive(Debug, Clone)]
pub struct MockHttpResponse {
    /// HTTP 状态码。
    pub status: u16,
    /// 可选的 `Content-Type`。
    pub content_type: Option<String>,
    /// 附加响应头。
    pub headers: Vec<(String, String)>,
    /// 响应体文本。
    pub body: String,
    /// 写出响应前的模拟延迟（毫秒），用于超时测试。
    pub delay_before_response_ms: u64,
}

impl MockHttpResponse {
    /// 构造 JSON 响应。
    pub fn json(status: u16, body: Value) -> Self {
        Self {
            status,
            content_type: Some("application/json".to_owned()),
            headers: Vec::new(),
            body: body.to_string(),
            delay_before_response_ms: 0,
        }
    }

    /// 构造 SSE 响应。
    pub fn sse(status: u16, body: String) -> Self {
        Self {
            status,
            content_type: Some("text/event-stream; charset=utf-8".to_owned()),
            headers: Vec::new(),
            body,
            delay_before_response_ms: 0,
        }
    }

    /// 构造空响应体响应（202/204/400/405 等）。
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            headers: Vec::new(),
            body: String::new(),
            delay_before_response_ms: 0,
        }
    }

    /// 追加响应头。
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// 设置写出响应前的模拟延迟（毫秒）。
    pub fn with_delay_ms(mut self, delay_ms: u64) -> Self {
        self.delay_before_response_ms = delay_ms;
        self
    }
}

/// 监听 `127.0.0.1` 随机端口的最小 Streamable HTTP mock 服务器。
pub struct HttpMockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<HttpRequestRecord>>>,
    task: JoinHandle<()>,
}

impl HttpMockServer {
    /// 启动 mock；`handler` 对每条请求同步返回响应。
    pub async fn start<F>(handler: F) -> Self
    where
        F: Fn(&HttpRequestRecord) -> MockHttpResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("绑定 HTTP mock 端口");
        let address = listener.local_addr().expect("读取 mock 监听地址");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let handler = Arc::new(handler);
        let task_requests = Arc::clone(&requests);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let handler = Arc::clone(&handler);
                let requests = Arc::clone(&task_requests);
                tokio::spawn(async move {
                    let _ = serve_http_connection(stream, handler, requests).await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            requests,
            task,
        }
    }

    /// 返回 `/mcp` 端点的完整 URL。
    pub fn endpoint(&self) -> String {
        format!("{}/mcp", self.base_url)
    }

    /// 返回已记录的全部请求快照。
    pub fn requests(&self) -> Vec<HttpRequestRecord> {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 按 HTTP 方法过滤请求快照。
    pub fn requests_by_method(&self, method: &str) -> Vec<HttpRequestRecord> {
        self.requests()
            .into_iter()
            .filter(|request| request.method == method)
            .collect()
    }

    /// 轮询等待满足条件的请求出现，超时后 panic。
    pub async fn wait_for<F>(&self, predicate: F) -> HttpRequestRecord
    where
        F: Fn(&HttpRequestRecord) -> bool,
    {
        for _ in 0..WAIT_ATTEMPTS {
            if let Some(record) = self
                .requests()
                .into_iter()
                .find(|request| predicate(request))
            {
                return record;
            }
            tokio::time::sleep(WAIT_INTERVAL).await;
        }
        panic!("等待 HTTP mock 请求超时");
    }
}

impl Drop for HttpMockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve_http_connection<F>(
    stream: tokio::net::TcpStream,
    handler: Arc<F>,
    requests: Arc<Mutex<Vec<HttpRequestRecord>>>,
) -> std::io::Result<()>
where
    F: Fn(&HttpRequestRecord) -> MockHttpResponse + Send + Sync + 'static,
{
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let Some(record) = read_request(&mut reader).await? else {
        return Ok(());
    };
    requests
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(record.clone());
    let response = handler(&record);
    if response.delay_before_response_ms > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(
            response.delay_before_response_ms,
        ))
        .await;
    }
    let raw = encode_response(&response);
    write_half.write_all(raw.as_bytes()).await?;
    write_half.flush().await?;
    write_half.shutdown().await?;
    Ok(())
}

async fn read_request<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> std::io::Result<Option<HttpRequestRecord>> {
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(None);
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or_default().to_owned();
    let headers = read_headers(reader).await?;
    let content_length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body_bytes = vec![0_u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body_bytes).await?;
    }
    let body = if body_bytes.is_empty() {
        None
    } else {
        serde_json::from_slice::<Value>(&body_bytes).ok()
    };
    Ok(Some(HttpRequestRecord {
        method,
        path,
        headers,
        body,
    }))
}

async fn read_headers<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> std::io::Result<BTreeMap<String, String>> {
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    Ok(headers)
}

fn encode_response(response: &MockHttpResponse) -> String {
    let mut raw = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        reason_phrase(response.status)
    );
    if let Some(content_type) = &response.content_type {
        raw.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    for (name, value) in &response.headers {
        raw.push_str(&format!("{name}: {value}\r\n"));
    }
    raw.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        response.body.len()
    ));
    raw.push_str(&response.body);
    raw
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        405 => "Method Not Allowed",
        _ => "Status",
    }
}
