//! 支持 resources/prompts 与目录通知/订阅的 MCP 内存双工 mock 服务器。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const BUFFER_BYTES: usize = 128 * 1024;
const WAIT_ATTEMPTS: usize = 400;
const WAIT_INTERVAL: Duration = Duration::from_millis(10);
/// legacy 协议版本。
pub const LEGACY_VERSION: &str = "2025-11-25";
/// 2026-07-28 协议版本。
pub const MODERN_VERSION: &str = "2026-07-28";
/// 订阅确认通知方法名。
pub const SUBSCRIPTION_ACK_METHOD: &str = "notifications/subscriptions/acknowledged";

/// mock 协议模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockMode {
    /// Legacy 握手协议。
    Legacy,
    /// 2026-07-28 无状态协议。
    Modern,
}

/// mock 目录与能力状态（可在测试中变更）。
#[derive(Clone)]
pub struct MockCatalog {
    /// server/discover 或 initialize 返回的能力。
    pub capabilities: Value,
    /// tools/list 返回的工具。
    pub tools: Vec<Value>,
    /// resources/list 返回的资源。
    pub resources: Vec<Value>,
    /// resources/templates/list 返回的模板。
    pub resource_templates: Vec<Value>,
    /// resources/read 按 URI 返回的完整结果。
    pub resource_contents: BTreeMap<String, Value>,
    /// prompts/list 返回的提示词。
    pub prompts: Vec<Value>,
    /// prompts/get 按名称返回的完整结果。
    pub prompt_results: BTreeMap<String, Value>,
    /// 是否拒绝 subscriptions/listen（-32601）。
    pub refuse_listen: bool,
}

impl MockCatalog {
    /// 使用给定能力创建空目录。
    pub fn new(capabilities: Value) -> Self {
        Self {
            capabilities,
            tools: Vec::new(),
            resources: Vec::new(),
            resource_templates: Vec::new(),
            resource_contents: BTreeMap::new(),
            prompts: Vec::new(),
            prompt_results: BTreeMap::new(),
            refuse_listen: false,
        }
    }

    /// 三类能力均声明 listChanged 的 mock 目录。
    pub fn with_full_capabilities(list_changed: bool) -> Self {
        Self::new(json!({
            "tools": {"listChanged": list_changed},
            "resources": {"listChanged": list_changed},
            "prompts": {"listChanged": list_changed},
        }))
    }

    /// 仅声明 tools 能力的 mock 目录。
    pub fn tools_only() -> Self {
        Self::new(json!({"tools": {}}))
    }
}

struct Inner {
    catalog: MockCatalog,
    requests: Vec<String>,
    listen_filters: Vec<Value>,
    listen_ids: Vec<Value>,
}

/// mock 服务器控制句柄：变更目录、推送通知、结束/观察订阅。
pub struct CatalogMockControl {
    inner: Arc<Mutex<Inner>>,
    outbound: mpsc::UnboundedSender<String>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl CatalogMockControl {
    /// 替换工具列表。
    pub fn set_tools(&self, tools: Vec<Value>) {
        lock(&self.inner).catalog.tools = tools;
    }

    /// 替换资源列表。
    pub fn set_resources(&self, resources: Vec<Value>) {
        lock(&self.inner).catalog.resources = resources;
    }

    /// 替换提示词列表。
    pub fn set_prompts(&self, prompts: Vec<Value>) {
        lock(&self.inner).catalog.prompts = prompts;
    }

    /// 设置 refuse_listen 开关（仅影响之后到达的 listen 请求）。
    pub fn set_refuse_listen(&self, refuse: bool) {
        lock(&self.inner).catalog.refuse_listen = refuse;
    }

    /// 返回记录到的全部请求方法名。
    pub fn methods(&self) -> Vec<String> {
        lock(&self.inner).requests.clone()
    }

    /// 返回指定方法的请求次数。
    pub fn method_count(&self, method: &str) -> usize {
        lock(&self.inner)
            .requests
            .iter()
            .filter(|item| item.as_str() == method)
            .count()
    }

    /// 返回收到的 subscriptions/listen 过滤字段。
    pub fn listen_filters(&self) -> Vec<Value> {
        lock(&self.inner).listen_filters.clone()
    }

    /// 向客户端发送一条无参数 JSON-RPC 通知。
    pub fn notify(&self, method: &str) {
        let line = json!({"jsonrpc": "2.0", "method": method}).to_string();
        let _ = self.outbound.send(line);
    }

    /// 结束当前（最后一个）订阅流：发送 `resultType: complete` 最终结果。
    pub fn close_listen(&self) {
        let id = lock(&self.inner).listen_ids.last().cloned();
        if let Some(id) = id {
            let line = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "resultType": "complete",
                    "_meta": {"io.modelcontextprotocol/subscriptionId": id}
                }
            })
            .to_string();
            let _ = self.outbound.send(line);
        }
    }

    /// 等待某方法至少出现 `count` 次。
    pub async fn wait_for_method(&self, method: &str, count: usize) {
        for _ in 0..WAIT_ATTEMPTS {
            if self.method_count(method) >= count {
                return;
            }
            tokio::time::sleep(WAIT_INTERVAL).await;
        }
        panic!("等待 mock 请求超时：{method} x{count}");
    }

    /// 等待收到至少 `count` 次 subscriptions/listen。
    pub async fn wait_for_listen(&self, count: usize) {
        for _ in 0..WAIT_ATTEMPTS {
            if self.listen_filters().len() >= count {
                return;
            }
            tokio::time::sleep(WAIT_INTERVAL).await;
        }
        panic!("等待 mock 订阅请求超时：x{count}");
    }

    /// 终止 mock 服务器任务。
    pub fn abort(&self) {
        if let Some(task) = lock(&self.task).take() {
            task.abort();
        }
    }
}

impl Drop for CatalogMockControl {
    fn drop(&mut self) {
        self.abort();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 启动可推送通知的 mock 服务器，返回客户端双工流与控制句柄。
pub fn spawn_catalog_mock(
    mode: MockMode,
    catalog: MockCatalog,
) -> (
    ReadHalf<DuplexStream>,
    WriteHalf<DuplexStream>,
    Arc<CatalogMockControl>,
) {
    let (client_io, server_io) = tokio::io::duplex(BUFFER_BYTES);
    let (client_read, client_write) = tokio::io::split(client_io);
    let (server_read, mut server_write) = tokio::io::split(server_io);
    let inner = Arc::new(Mutex::new(Inner {
        catalog,
        requests: Vec::new(),
        listen_filters: Vec::new(),
        listen_ids: Vec::new(),
    }));
    let (outbound, mut rx) = mpsc::unbounded_channel::<String>();
    let task_inner = Arc::clone(&inner);
    let task = tokio::spawn(async move {
        let mut lines = BufReader::new(server_read).lines();
        loop {
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(line)) => {
                        for reply in handle_message(mode, &task_inner, line.trim()) {
                            if write_line(&mut server_write, &reply).await.is_err() {
                                return;
                            }
                        }
                    }
                    _ => return,
                },
                outbound_line = rx.recv() => match outbound_line {
                    Some(line) => {
                        if write_line(&mut server_write, &line).await.is_err() {
                            return;
                        }
                    }
                    None => return,
                },
            }
        }
    });
    let control = Arc::new(CatalogMockControl {
        inner,
        outbound,
        task: Mutex::new(Some(task)),
    });
    (client_read, client_write, control)
}

async fn write_line(writer: &mut WriteHalf<DuplexStream>, line: &str) -> std::io::Result<()> {
    let mut data = line.to_owned();
    data.push('\n');
    writer.write_all(data.as_bytes()).await?;
    writer.flush().await
}

fn handle_message(mode: MockMode, inner: &Arc<Mutex<Inner>>, line: &str) -> Vec<String> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return Vec::new();
    };
    lock(inner).requests.push(method.to_owned());
    let Some(id) = message.get("id").cloned() else {
        return Vec::new();
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": LEGACY_VERSION,
            "capabilities": lock(inner).catalog.capabilities,
            "serverInfo": {"name": "catalog-mock", "version": "1.0.0"},
            "instructions": "mock instructions",
        })),
        "server/discover" => Ok(json!({
            "resultType": "complete",
            "supportedVersions": [MODERN_VERSION],
            "capabilities": lock(inner).catalog.capabilities,
            "ttlMs": 0,
            "cacheScope": "private",
            "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "catalog-mock", "version": "1.0.0"}},
        })),
        "tools/list" => Ok(json!({"tools": lock(inner).catalog.tools})),
        "resources/list" => Ok(json!({"resources": lock(inner).catalog.resources})),
        "resources/templates/list" => {
            Ok(json!({"resourceTemplates": lock(inner).catalog.resource_templates}))
        }
        "resources/read" => {
            let uri = params
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or_default();
            lock(inner)
                .catalog
                .resource_contents
                .get(uri)
                .cloned()
                .ok_or_else(|| (-32_602, format!("未知资源：{uri}")))
        }
        "prompts/list" => Ok(json!({"prompts": lock(inner).catalog.prompts})),
        "prompts/get" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            lock(inner)
                .catalog
                .prompt_results
                .get(name)
                .cloned()
                .ok_or_else(|| (-32_602, format!("未知提示词：{name}")))
        }
        "subscriptions/listen" if mode == MockMode::Modern => {
            let mut guard = lock(inner);
            if guard.catalog.refuse_listen {
                return vec![error_line(&id, -32_601, "subscriptions/listen 不受支持")];
            }
            let filter = params.get("notifications").cloned().unwrap_or(Value::Null);
            guard.listen_filters.push(filter.clone());
            guard.listen_ids.push(id.clone());
            let ack = json!({
                "jsonrpc": "2.0",
                "method": SUBSCRIPTION_ACK_METHOD,
                "params": {
                    "notifications": filter,
                    "_meta": {"io.modelcontextprotocol/subscriptionId": id}
                }
            });
            return vec![ack.to_string()];
        }
        "ping" => Ok(json!({})),
        _ => Err((-32_601, format!("未知方法：{method}"))),
    };
    match result {
        Ok(result) => vec![json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()],
        Err((code, message)) => vec![error_line(&id, code, &message)],
    }
}

fn error_line(id: &Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}
