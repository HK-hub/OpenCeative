//! 本地 IPC 传输层：Windows 命名管道 / Unix domain socket 上的行分隔 JSON-RPC。
//!
//! 后台读写任务实现请求多路复用与通知广播：响应按请求 id 关联，
//! 通知进入有界广播通道；连接关闭时清理全部未决请求。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::{SinkExt, StreamExt};
use oc_protocol::{
    ClientInfo, EventSubscribeParams, EventSubscribeResult, HealthResult, InitializeParams,
    InitializeResult, MAX_IPC_FRAME_BYTES, PROTOCOL_VERSION, RequestId, RpcError, RpcNotification,
    RpcRequest, RpcResponse, capabilities, methods,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::codec::{Framed, LinesCodec};

use crate::error::ClientError;

const INITIAL_REQUEST_ID: i64 = 1;
const OUTBOUND_QUEUE_CAPACITY: usize = 64;
const NOTIFICATION_CHANNEL_CAPACITY: usize = 256;
const CLIENT_CAPABILITIES: [&str; 17] = [
    capabilities::EVENTS_CURSOR,
    capabilities::CONTROLLER_LEASE,
    capabilities::PROJECT_MANAGE,
    capabilities::SESSION_MANAGE,
    capabilities::AGENT_TURN,
    capabilities::TOOL_APPROVAL,
    capabilities::TOOL_QUESTION,
    capabilities::CONTEXT_COMPACTION,
    capabilities::CONFIG_MANAGE,
    capabilities::COST_LEDGER,
    capabilities::GOAL_MANAGE,
    capabilities::WORKSPACE_SEARCH,
    capabilities::WORKSPACE_GIT_DIFF,
    capabilities::TERMINAL_SESSIONS,
    capabilities::EVENT_TRIGGER_MANAGE,
    capabilities::TEAM_ROSTER,
    capabilities::WORKTREE_LIST,
];

type PendingRequest = oneshot::Sender<Result<Value, RpcError>>;

/// 连接本地 Core 的 JSON-RPC 客户端，支持并发请求与事件通知订阅。
pub struct LocalClient {
    outbound: mpsc::Sender<String>,
    pending: Arc<Mutex<HashMap<i64, PendingRequest>>>,
    notifications: broadcast::Sender<RpcNotification>,
    next_id: AtomicI64,
    closed: Arc<AtomicBool>,
    writer: JoinHandle<()>,
    reader: JoinHandle<()>,
}

impl Drop for LocalClient {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        self.writer.abort();
        self.reader.abort();
    }
}

impl LocalClient {
    /// 连接已存在的本地 IPC 端点。
    ///
    /// Windows 端点形如 `\\.\pipe\<name>`；Unix 端点为 socket 文件路径。
    pub async fn connect(endpoint: &str) -> Result<Self, ClientError> {
        #[cfg(unix)]
        let stream = tokio::net::UnixStream::connect(endpoint).await?;
        #[cfg(windows)]
        let stream = tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint)?;
        Ok(Self::from_stream(stream))
    }

    /// 从任意双向字节流创建客户端（用于测试替身或嵌入传输）。
    pub fn from_stream<S>(stream: S) -> Self
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let framed = Framed::new(stream, LinesCodec::new_with_max_length(MAX_IPC_FRAME_BYTES));
        let (mut sink, mut stream) = framed.split();
        let (outbound, mut outbound_rx) = mpsc::channel::<String>(OUTBOUND_QUEUE_CAPACITY);
        let writer_closed = Arc::new(AtomicBool::new(false));
        let writer_flag = Arc::clone(&writer_closed);
        let writer = tokio::spawn(async move {
            while let Some(line) = outbound_rx.recv().await {
                if sink.send(line).await.is_err() {
                    break;
                }
            }
            writer_flag.store(true, Ordering::Release);
        });
        let pending: Arc<Mutex<HashMap<i64, PendingRequest>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let notifications = broadcast::channel(NOTIFICATION_CHANNEL_CAPACITY).0;
        let closed = Arc::new(AtomicBool::new(false));
        let reader_pending = Arc::clone(&pending);
        let reader_notifications = notifications.clone();
        let reader_closed = Arc::clone(&closed);
        let reader = tokio::spawn(async move {
            while let Some(frame) = stream.next().await {
                let Ok(line) = frame else {
                    break;
                };
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                dispatch_frame(value, &reader_pending, &reader_notifications);
            }
            reader_closed.store(true, Ordering::Release);
            reader_pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
        });
        Self {
            outbound,
            pending,
            notifications,
            next_id: AtomicI64::new(INITIAL_REQUEST_ID),
            closed,
            writer,
            reader,
        }
    }

    /// 连接是否已关闭（读线程结束或写任务退出）。
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// 完成协议版本、认证与能力协商握手。
    pub async fn initialize(
        &self,
        client_name: &str,
        client_version: &str,
        auth_token: &str,
    ) -> Result<InitializeResult, ClientError> {
        let params = InitializeParams {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            client: ClientInfo {
                name: client_name.to_owned(),
                version: client_version.to_owned(),
            },
            capabilities: CLIENT_CAPABILITIES
                .iter()
                .map(|capability| (*capability).to_owned())
                .collect(),
            auth_token: auth_token.to_owned(),
        };
        self.call(methods::INITIALIZE, &params).await
    }

    /// 调用 `runtime.health` 并返回类型化健康快照。
    pub async fn health(&self) -> Result<HealthResult, ClientError> {
        self.call(methods::RUNTIME_HEALTH, &serde_json::json!({}))
            .await
    }

    /// 订阅指定会话的实时事件通知，返回后续通知广播接收器。
    pub async fn subscribe_events(
        &self,
        session_id: &str,
        after_seq: u64,
    ) -> Result<broadcast::Receiver<RpcNotification>, ClientError> {
        let receiver = self.notifications.subscribe();
        let params = EventSubscribeParams {
            session_id: session_id.to_owned(),
            after_seq,
        };
        let _: EventSubscribeResult = self.call(methods::EVENT_SUBSCRIBE, &params).await?;
        Ok(receiver)
    }

    /// 获取原始通知广播接收器（用于自定义通知类型）。
    pub fn subscribe_notifications(&self) -> broadcast::Receiver<RpcNotification> {
        self.notifications.subscribe()
    }

    /// 发送一次请求并等待按 id 关联的响应。
    pub async fn call<T: DeserializeOwned, P: Serialize>(
        &self,
        method: &str,
        params: &P,
    ) -> Result<T, ClientError> {
        let numeric_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let request = RpcRequest::from_params(RequestId::Integer(numeric_id), method, params)?;
        let line = serde_json::to_string(&request)?;
        let (sender, receiver) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(numeric_id, sender);
        if self.outbound.send(line).await.is_err() {
            self.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&numeric_id);
            return Err(ClientError::ConnectionClosed);
        }
        let value = match receiver.await {
            Ok(Ok(value)) => value,
            Ok(Err(error)) => return Err(ClientError::Rpc(error)),
            Err(_) => return Err(ClientError::ConnectionClosed),
        };
        serde_json::from_value(value).map_err(ClientError::Json)
    }
}

fn dispatch_frame(
    value: Value,
    pending: &Arc<Mutex<HashMap<i64, PendingRequest>>>,
    notifications: &broadcast::Sender<RpcNotification>,
) {
    if value.get("id").is_some() {
        let Ok(response) = serde_json::from_value::<RpcResponse>(value) else {
            return;
        };
        let RequestId::Integer(id) = response.id else {
            return;
        };
        let sender = pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        if let Some(sender) = sender {
            let outcome = match response.error {
                Some(error) => Err(error),
                None => response.result.ok_or_else(|| {
                    RpcError::new(
                        oc_protocol::JsonRpcErrorCode::INTERNAL_ERROR,
                        "响应缺少 result",
                    )
                }),
            };
            let _ = sender.send(outcome);
        }
        return;
    }
    if let Ok(notification) = serde_json::from_value::<RpcNotification>(value) {
        let _ = notifications.send(notification);
    }
}
