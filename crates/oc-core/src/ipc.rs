//! 本地 IPC 服务：Windows 命名管道与 Unix domain socket。
//!
//! 第一方协议以换行分隔 JSON-RPC 帧传输；每个连接独立维护握手状态。
//! 传输层只调用 `CoreService::handle`，不包含业务状态。

use std::io;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use oc_protocol::{
    JsonRpcErrorCode, MAX_IPC_FRAME_BYTES, RequestId, RpcError, RpcRequest, RpcResponse,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio_util::codec::{Framed, LinesCodec, LinesCodecError};

use crate::CoreService;
use crate::rpc::ConnectionState;

const FRAME_TOO_LARGE_MESSAGE: &str = "IPC 帧超过最大长度限制";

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
    let mut framed = Framed::new(stream, LinesCodec::new_with_max_length(MAX_IPC_FRAME_BYTES));
    let mut state = ConnectionState::default();

    loop {
        match framed.next().await {
            None => break,
            Some(Ok(line)) => {
                let response = match serde_json::from_str::<RpcRequest>(&line) {
                    Ok(request) => service.handle(&mut state, request).await,
                    Err(error) => RpcResponse::error(
                        RequestId::Null,
                        RpcError::new(
                            JsonRpcErrorCode::PARSE_ERROR,
                            format!("请求 JSON 无效：{error}"),
                        ),
                    ),
                };
                write_response(&mut framed, &response).await?;
            }
            Some(Err(LinesCodecError::MaxLineLengthExceeded)) => {
                let response = RpcResponse::error(
                    RequestId::Null,
                    RpcError::new(JsonRpcErrorCode::PARSE_ERROR, FRAME_TOO_LARGE_MESSAGE),
                );
                let _ = write_response(&mut framed, &response).await;
                break;
            }
            Some(Err(LinesCodecError::Io(error))) => return Err(IpcError::Io(error)),
        }
    }
    Ok(())
}

async fn write_response<S>(
    framed: &mut Framed<S, LinesCodec>,
    response: &RpcResponse,
) -> Result<(), IpcError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let line = serde_json::to_string(response)?;
    framed.send(line).await.map_err(|error| match error {
        LinesCodecError::Io(error) => IpcError::Io(error),
        LinesCodecError::MaxLineLengthExceeded => {
            IpcError::Io(io::Error::other(FRAME_TOO_LARGE_MESSAGE))
        }
    })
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
