//! 内存双工 stdio mock：换行分隔 JSON-RPC 请求与通知记录。

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::task::JoinHandle;

use super::constants::{DUPLEX_BUFFER_BYTES, WAIT_ATTEMPTS, WAIT_INTERVAL};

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
