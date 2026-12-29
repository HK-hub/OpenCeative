//! 本地 IPC 服务：Windows 命名管道与 Unix domain socket。
//!
//! 第一方协议以换行分隔 JSON-RPC 帧传输；每个连接独立维护握手状态。
//! 传输层只调用 `CoreService::handle`，不包含业务状态。

use std::io;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use oc_protocol::{
    EventDesyncNotice, EventNotification, EventSubscribeParams, JSON_RPC_VERSION, JsonRpcErrorCode,
    MAX_IPC_FRAME_BYTES, RequestId, RpcError, RpcNotification, RpcRequest, RpcResponse,
    TransientEventNotification, methods,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio_util::codec::{Framed, LinesCodec, LinesCodecError};

use crate::CoreService;
use crate::rpc::ConnectionState;

const FRAME_TOO_LARGE_MESSAGE: &str = "IPC 帧超过最大长度限制";
const OUTBOUND_QUEUE_CAPACITY: usize = 256;
const EVENT_POLL_INTERVAL: Duration = Duration::from_millis(50);
const EVENT_PUMP_PAGE_SIZE: u32 = 200;
const WRITER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(1);

#[cfg(unix)]
const UNIX_SOCKET_PERMISSIONS: u32 = 0o600;

/// 本地 IPC 服务错误。
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    /// 端点创建、权限设置或连接读写失败。
    #[error("IPC I/O 错误：{0}")]
    Io(#[from] io::Error),
    /// 响应序列化失败。
    #[error("IPC 响应序列化失败：{0}")]
    Json(#[from] serde_json::Error),
    /// 当前平台没有可用的本地 IPC 实现。
    #[error("当前平台不支持本地 IPC")]
    UnsupportedPlatform,
}

/// 在指定本地端点运行 Core JSON-RPC 服务，直到收到关闭信号。
///
/// 每个已连接客户端在独立 Tokio 任务中处理；慢客户端或序列化失败不会阻塞
/// accept 循环。关闭时停止接收新连接；已建立连接由运行时回收。
#[cfg(unix)]
pub async fn serve(
    endpoint: String,
    service: Arc<CoreService>,
    shutdown: watch::Receiver<bool>,
) -> Result<(), IpcError> {
    serve_unix(endpoint, service, shutdown).await
}

/// 在指定 Windows 命名管道上运行 Core JSON-RPC 服务，直到收到关闭信号。
#[cfg(windows)]
pub async fn serve(
    endpoint: String,
    service: Arc<CoreService>,
    shutdown: watch::Receiver<bool>,
) -> Result<(), IpcError> {
    serve_windows(endpoint, service, shutdown).await
}

/// 非 Windows/Unix 平台的占位实现。
#[cfg(not(any(unix, windows)))]
pub async fn serve(
    _endpoint: String,
    _service: Arc<CoreService>,
    _shutdown: watch::Receiver<bool>,
) -> Result<(), IpcError> {
    Err(IpcError::UnsupportedPlatform)
}

pub(crate) async fn handle_connection<S>(
    stream: S,
    service: Arc<CoreService>,
) -> Result<(), IpcError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // 使用 LinesCodec 统一处理换行帧、CRLF 与最大长度限制，避免手工
    // read_line 在发现超长前已经无界分配内存。
    let framed = Framed::new(stream, LinesCodec::new_with_max_length(MAX_IPC_FRAME_BYTES));
    let (mut sink, mut stream) = framed.split();
    let (outbound_tx, mut outbound_rx) = mpsc::channel::<String>(OUTBOUND_QUEUE_CAPACITY);
    let mut writer = tokio::spawn(async move {
        while let Some(line) = outbound_rx.recv().await {
            sink.send(line).await.map_err(|error| match error {
                LinesCodecError::Io(error) => IpcError::Io(error),
                LinesCodecError::MaxLineLengthExceeded => {
                    IpcError::Io(io::Error::other("IPC 写回帧超过最大长度限制"))
                }
            })?;
        }
        Ok::<(), IpcError>(())
    });
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let mut pumps = JoinSet::new();
    let result = connection_loop(&mut stream, &outbound_tx, &service, &mut pumps, cancel_rx).await;
    let _ = cancel_tx.send(true);
    pumps.abort_all();
    while pumps.join_next().await.is_some() {}
    drop(outbound_tx);
    let writer_result = match tokio::time::timeout(WRITER_SHUTDOWN_TIMEOUT, &mut writer).await {
        Ok(Ok(writer_result)) => writer_result,
        Ok(Err(error)) => Err(IpcError::Io(io::Error::other(error))),
        Err(_) => {
            writer.abort();
            Err(IpcError::Io(io::Error::new(
                io::ErrorKind::TimedOut,
                "IPC 写回任务关闭超时",
            )))
        }
    };
    match (result, writer_result) {
        (Err(error), _) => Err(error),
        (Ok(()), Err(error)) => Err(error),
        (Ok(()), Ok(())) => Ok(()),
    }
}

async fn connection_loop<S>(
    stream: &mut futures_util::stream::SplitStream<Framed<S, LinesCodec>>,
    outbound_tx: &mpsc::Sender<String>,
    service: &Arc<CoreService>,
    pumps: &mut JoinSet<()>,
    cancel_rx: watch::Receiver<bool>,
) -> Result<(), IpcError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut state = ConnectionState::default();
    loop {
        match stream.next().await {
            None => break,
            Some(Ok(line)) => {
                let (response, subscribe) = match serde_json::from_str::<RpcRequest>(&line) {
                    Ok(request) => {
                        let subscribe = subscribe_params(&request);
                        (service.handle(&mut state, request).await, subscribe)
                    }
                    Err(error) => (
                        RpcResponse::error(
                            RequestId::Null,
                            RpcError::new(
                                JsonRpcErrorCode::PARSE_ERROR,
                                format!("请求 JSON 无效：{error}"),
                            ),
                        ),
                        None,
                    ),
                };
                let succeeded = response.error.is_none();
                let serialized = serde_json::to_string(&response)?;
                if outbound_tx.send(serialized).await.is_err() {
                    break;
                }
                if succeeded && let Some(params) = subscribe {
                    let service = Arc::clone(service);
                    let tx = outbound_tx.clone();
                    let cancel = cancel_rx.clone();
                    pumps.spawn(async move {
                        event_pump(service, params, tx, cancel).await;
                    });
                }
            }
            Some(Err(LinesCodecError::MaxLineLengthExceeded)) => {
                let response = RpcResponse::error(
                    RequestId::Null,
                    RpcError::new(JsonRpcErrorCode::PARSE_ERROR, FRAME_TOO_LARGE_MESSAGE),
                );
                if let Ok(line) = serde_json::to_string(&response) {
                    let _ = outbound_tx.send(line).await;
                }
                break;
            }
            Some(Err(LinesCodecError::Io(error))) => return Err(IpcError::Io(error)),
        }
    }
    Ok(())
}

fn subscribe_params(request: &RpcRequest) -> Option<EventSubscribeParams> {
    if request.method != methods::EVENT_SUBSCRIBE {
        return None;
    }
    request
        .params
        .clone()
        .and_then(|params| serde_json::from_value(params).ok())
}

async fn event_pump(
    service: Arc<CoreService>,
    params: EventSubscribeParams,
    tx: mpsc::Sender<String>,
    mut cancel: watch::Receiver<bool>,
) {
    let mut cursor = params.after_seq;
    let mut deltas = service.subscribe_transient_events();
    let mut interval = tokio::time::interval(EVENT_POLL_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        if *cancel.borrow() {
            return;
        }
        loop {
            let page = match service
                .list_events_page(&params.session_id, cursor, EVENT_PUMP_PAGE_SIZE)
                .await
            {
                Ok(page) => page,
                Err(error) => {
                    tracing::warn!(error = %error, "事件订阅读取失败，结束订阅");
                    return;
                }
            };
            if page.events.is_empty() {
                break;
            }
            let full_page = page.events.len() >= EVENT_PUMP_PAGE_SIZE as usize;
            for event in page.events {
                cursor = event.seq;
                let Some(line) = event_notification_line(event) else {
                    return;
                };
                match tx.try_send(line) {
                    Ok(()) => {}
                    Err(mpsc::error::TrySendError::Full(_)) => {
                        send_desync_notice(&tx, &params.session_id, cursor);
                        return;
                    }
                    Err(mpsc::error::TrySendError::Closed(_)) => return,
                }
            }
            if !full_page {
                break;
            }
        }
        tokio::select! {
            _ = cancel.changed() => return,
            _ = interval.tick() => {}
            delta = deltas.recv() => {
                match delta {
                    Ok(notification) if notification.session_id == params.session_id => {
                        let Some(line) = delta_notification_line(notification) else {
                            return;
                        };
                        match tx.try_send(line) {
                            Ok(()) => {}
                            Err(mpsc::error::TrySendError::Full(_)) => {
                                send_desync_notice(&tx, &params.session_id, cursor);
                                return;
                            }
                            Err(mpsc::error::TrySendError::Closed(_)) => return,
                        }
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Closed) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        send_desync_notice(&tx, &params.session_id, cursor);
                        return;
                    }
                }
            }
        }
    }
}

fn event_notification_line(event: oc_protocol::Event) -> Option<String> {
    let params = serde_json::to_value(EventNotification { event }).ok()?;
    let notification = RpcNotification {
        jsonrpc: JSON_RPC_VERSION.to_owned(),
        method: methods::EVENT_NOTIFICATION.to_owned(),
        params: Some(params),
    };
    serde_json::to_string(&notification).ok()
}

fn send_desync_notice(tx: &mpsc::Sender<String>, session_id: &str, after_seq: u64) {
    let Ok(params) = serde_json::to_value(EventDesyncNotice {
        session_id: session_id.to_owned(),
        after_seq,
        requires_snapshot: true,
    }) else {
        return;
    };
    let notification = RpcNotification {
        jsonrpc: JSON_RPC_VERSION.to_owned(),
        method: methods::EVENT_DESYNC_NOTIFICATION.to_owned(),
        params: Some(params),
    };
    if let Ok(line) = serde_json::to_string(&notification) {
        let _ = tx.try_send(line);
    }
}

fn delta_notification_line(notification: TransientEventNotification) -> Option<String> {
    let params = serde_json::to_value(notification).ok()?;
    let notification = RpcNotification {
        jsonrpc: JSON_RPC_VERSION.to_owned(),
        method: methods::EVENT_DELTA_NOTIFICATION.to_owned(),
        params: Some(params),
    };
    serde_json::to_string(&notification).ok()
}

fn spawn_connection<S>(stream: S, service: Arc<CoreService>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    drop(tokio::spawn(async move {
        if let Err(error) = handle_connection(stream, service).await {
            // 仅记录错误类型与消息，不记录请求内容，避免 Token 或用户数据入日志。
            tracing::warn!(error = %error, "IPC 连接处理失败");
        }
    }));
}

#[cfg(unix)]
async fn serve_unix(
    endpoint: String,
    service: Arc<CoreService>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), IpcError> {
    use std::os::unix::fs::PermissionsExt;

    if *shutdown.borrow() {
        return Ok(());
    }
    let path = std::path::Path::new(&endpoint);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    if path.exists() {
        // Unix socket 在异常退出后会留下不可连接的文件；启动前清理旧端点。
        std::fs::remove_file(path)?;
    }

    let listener = tokio::net::UnixListener::bind(path)?;
    std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(UNIX_SOCKET_PERMISSIONS),
    )?;

    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            result = listener.accept() => {
                let (stream, _) = result?;
                spawn_connection(stream, Arc::clone(&service));
            }
        }
    }

    let _ = std::fs::remove_file(path);
    Ok(())
}

#[cfg(windows)]
async fn serve_windows(
    endpoint: String,
    service: Arc<CoreService>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), IpcError> {
    use tokio::net::windows::named_pipe::ServerOptions;

    if *shutdown.borrow() {
        return Ok(());
    }

    // first_pipe_instance 防止同名的其他服务抢占端点；认证仍由握手 Token 完成。
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&endpoint)?;

    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            result = server.connect() => {
                result?;
                let connected = server;
                server = ServerOptions::new().create(&endpoint)?;
                spawn_connection(connected, Arc::clone(&service));
            }
        }
    }
    Ok(())
}
