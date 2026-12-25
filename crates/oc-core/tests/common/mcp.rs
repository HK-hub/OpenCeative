//! MCP 集成测试公共夹具：内存双工 stdio mock 与最小 Streamable HTTP mock。
//!
//! 这里只模拟协议对端，不复制生产实现：stdio mock 使用换行分隔 JSON-RPC，
//! HTTP mock 只支持单次请求-响应并显式 `Connection: close`，足够覆盖
//! `rmcp` 的 stdio 与 Streamable HTTP 客户端行为。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oc_core::harness::{
    McpError, McpFuture, McpHandshakeMode, McpServerConfig, McpSession, McpSessionFactory,
    McpSessionOptions, McpTransportConfig,
};
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf,
};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// 测试默认客户端版本。
pub const TEST_CLIENT_VERSION: &str = "0.1.0";
/// 测试默认请求/握手超时（毫秒）。
pub const TEST_TIMEOUT_MS: u64 = 5_000;
/// JSON-RPC 方法不存在错误码。
pub const RPC_METHOD_NOT_FOUND: i64 = -32_601;
/// JSON-RPC 参数非法错误码。
pub const RPC_INVALID_PARAMS: i64 = -32_602;
/// 双工流缓冲区大小（字节）。
const DUPLEX_BUFFER_BYTES: usize = 64 * 1024;
/// 等待 mock 收到指定消息的最大轮询次数。
const WAIT_ATTEMPTS: usize = 200;
/// 等待 mock 收到指定消息的轮询间隔。
const WAIT_INTERVAL: Duration = Duration::from_millis(10);

/// mock 服务器对一次 JSON-RPC 请求的响应策略。
#[derive(Debug, Clone)]
pub enum MockReply {
    /// 返回 JSON-RPC `result`。
    Result(Value),
    /// 返回 JSON-RPC `error`。
    Error {
        /// JSON-RPC 错误码。
        code: i64,
        /// 错误消息。
        message: String,
    },
}

impl MockReply {
    /// 构造 `result` 响应。
    pub fn result(result: Value) -> Self {
        Self::Result(result)
    }

    /// 构造 `error` 响应。
    pub fn error(code: i64, message: impl Into<String>) -> Self {
        Self::Error {
            code,
            message: message.into(),
        }
    }
}

/// 线路上观察到的消息记录（请求与通知按到达顺序保存）。
#[derive(Clone, Default)]
pub struct MockLog {
    requests: Arc<Mutex<Vec<Value>>>,
    notifications: Arc<Mutex<Vec<String>>>,
}

impl MockLog {
    fn record(&self, message: &Value) {
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return;
        };
        if message.get("id").is_some() {
            self.requests
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(message.clone());
        } else {
            self.notifications
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(method.to_owned());
        }
    }

    /// 按到达顺序返回全部 JSON-RPC 请求原始消息（不含通知）。
    pub fn messages(&self) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 按到达顺序返回请求方法名（不含通知）。
    pub fn methods(&self) -> Vec<String> {
        self.messages()
            .iter()
            .filter_map(|message| message.get("method").and_then(Value::as_str))
            .map(str::to_owned)
            .collect()
    }

    /// 返回指定方法的全部 JSON-RPC 请求（不含通知）。
    pub fn requests_for(&self, method: &str) -> Vec<Value> {
        self.messages()
            .into_iter()
            .filter(|message| message.get("method").and_then(Value::as_str) == Some(method))
            .collect()
    }

    /// 返回收到的通知方法名。
    pub fn notifications(&self) -> Vec<String> {
        self.notifications
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 轮询等待指定通知方法到达，超时后 panic。
    pub async fn wait_for_notification(&self, method: &str) {
        for _ in 0..WAIT_ATTEMPTS {
            if self
                .notifications()
                .iter()
                .any(|notification| notification == method)
            {
                return;
            }
            tokio::time::sleep(WAIT_INTERVAL).await;
        }
        panic!("等待 mock 通知超时：{method}");
    }
}

/// 启动基于内存双工流的换行分隔 JSON-RPC mock 服务器。
///
/// 返回客户端侧读写半端（交给 `RmcpSession::connect_io`）、观测日志与后台任务句柄。
/// 客户端关闭连接后服务器循环自然退出；测试结束时可调用 `abort` 避免任务泄漏。
pub fn spawn_stdio_mock<F>(
    handler: F,
) -> (
    (ReadHalf<DuplexStream>, WriteHalf<DuplexStream>),
    MockLog,
    JoinHandle<()>,
)
where
    F: Fn(&Value) -> MockReply + Send + Sync + 'static,
{
    let (client_io, server_io) = tokio::io::duplex(DUPLEX_BUFFER_BYTES);
    let (client_read, client_write) = tokio::io::split(client_io);
    let (server_read, mut server_write) = tokio::io::split(server_io);
    let log = MockLog::default();
    let task_log = log.clone();
    let handler = Arc::new(handler);
    let task = tokio::spawn(async move {
        let mut lines = BufReader::new(server_read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(message) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            task_log.record(&message);
            let Some(id) = message.get("id").cloned() else {
                continue;
            };
            if message.get("method").is_none() {
                continue;
            }
            let envelope = match handler(&message) {
                MockReply::Result(result) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": result,
                }),
                MockReply::Error { code, message } => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": code, "message": message },
                }),
            };
            let Ok(mut encoded) = serde_json::to_string(&envelope) else {
                continue;
            };
            encoded.push('\n');
            if server_write.write_all(encoded.as_bytes()).await.is_err() {
                break;
            }
            if server_write.flush().await.is_err() {
                break;
            }
        }
    });
    ((client_read, client_write), log, task)
}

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
}

impl MockHttpResponse {
    /// 构造 JSON 响应。
    pub fn json(status: u16, body: Value) -> Self {
        Self {
            status,
            content_type: Some("application/json".to_owned()),
            headers: Vec::new(),
            body: body.to_string(),
        }
    }

    /// 构造 SSE 响应。
    pub fn sse(status: u16, body: String) -> Self {
        Self {
            status,
            content_type: Some("text/event-stream; charset=utf-8".to_owned()),
            headers: Vec::new(),
            body,
        }
    }

    /// 构造空响应体响应（202/204/400/405 等）。
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            headers: Vec::new(),
            body: String::new(),
        }
    }

    /// 追加响应头。
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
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
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(());
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or_default().to_owned();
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
    let record = HttpRequestRecord {
        method,
        path,
        headers,
        body,
    };
    requests
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(record.clone());
    let response = handler(&record);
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
    write_half.write_all(raw.as_bytes()).await?;
    write_half.flush().await?;
    write_half.shutdown().await?;
    Ok(())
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

/// 固定返回同一个已建立会话的工厂，用于驱动双工 mock 会话。
pub struct StaticSessionFactory {
    session: Arc<dyn McpSession>,
    connects: Arc<AtomicUsize>,
}

impl StaticSessionFactory {
    /// 以给定会话创建工厂。
    pub fn new(session: Arc<dyn McpSession>) -> Self {
        Self {
            session,
            connects: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// 记录到的连接次数。
    pub fn connect_count(&self) -> usize {
        self.connects.load(Ordering::SeqCst)
    }
}

impl McpSessionFactory for StaticSessionFactory {
    fn connect(
        &self,
        _config: &McpServerConfig,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        let session = Arc::clone(&self.session);
        Box::pin(async move { Ok(session) })
    }
}

/// 始终拒绝连接的会话工厂，用于只验证配置校验与管理器行为的测试。
pub struct UnreachableSessionFactory;

impl McpSessionFactory for UnreachableSessionFactory {
    fn connect(
        &self,
        config: &McpServerConfig,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>> {
        let name = config.name.clone();
        Box::pin(async move { Err(McpError::NotConnected(name)) })
    }
}

/// 构造一个合法的 stdio MCP 服务器配置。
pub fn stdio_config(name: &str, handshake: McpHandshakeMode) -> McpServerConfig {
    McpServerConfig {
        name: name.to_owned(),
        enabled: true,
        transport: McpTransportConfig::Stdio {
            command: "mock-mcp-server".to_owned(),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
        },
        handshake,
        request_timeout_ms: TEST_TIMEOUT_MS,
    }
}

/// 构造一个 Streamable HTTP MCP 服务器配置。
pub fn http_config(
    name: &str,
    url: String,
    handshake: McpHandshakeMode,
    credential_ref: Option<&str>,
) -> McpServerConfig {
    McpServerConfig {
        name: name.to_owned(),
        enabled: true,
        transport: McpTransportConfig::StreamableHttp {
            url,
            headers: BTreeMap::new(),
            credential_ref: credential_ref.map(str::to_owned),
            credential_header: None,
            credential_prefix: None,
        },
        handshake,
        request_timeout_ms: TEST_TIMEOUT_MS,
    }
}

/// 构造测试用会话参数。
pub fn session_options(handshake: McpHandshakeMode, client_name: &str) -> McpSessionOptions {
    McpSessionOptions {
        handshake,
        client_name: client_name.to_owned(),
        client_version: TEST_CLIENT_VERSION.to_owned(),
        timeout_ms: TEST_TIMEOUT_MS,
    }
}

/// 创建未触发的取消令牌对。
pub fn cancel_channel() -> (
    tokio::sync::watch::Sender<bool>,
    tokio::sync::watch::Receiver<bool>,
) {
    tokio::sync::watch::channel(false)
}
