//! 终端守护进程：独立持有 PTY 会话，Core 重启后可通过本地端点重新附着。

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio_util::codec::{Framed, LinesCodec};

use crate::harness::clock::{SystemClock, UuidIdGenerator};
use crate::harness::settings::HarnessSettings;

use super::daemon_protocol::{
    DaemonRequest, DaemonResponse, ListParams, MAX_DAEMON_FRAME_BYTES, METHOD_LIST, METHOD_PING,
    METHOD_READ, METHOD_REMOVE, METHOD_RESIZE, METHOD_SPAWN, METHOD_TERMINATE, METHOD_WRITE,
    ReadParams, ReadResult, ResizeParams, TerminalIdParams, WriteParams,
};
use super::in_process::InProcessTerminalSessionSupervisor;
use super::ports::TerminalSessionSupervisor;
use super::types::{TerminalOutputChunk, TerminalSessionError, TerminalSpawnRequest};

/// 终端守护进程：包装一个进程内监督器并暴露本地行分隔 JSON 服务。
pub struct TerminalDaemon {
    supervisor: Arc<dyn TerminalSessionSupervisor>,
}

impl TerminalDaemon {
    /// 使用指定监督器创建守护进程。
    pub fn new(supervisor: Arc<dyn TerminalSessionSupervisor>) -> Self {
        Self { supervisor }
    }

    /// 使用默认设置创建进程内监督器并创建守护进程。
    pub fn with_defaults() -> Self {
        let supervisor = InProcessTerminalSessionSupervisor::new(
            Arc::new(HarnessSettings::default()),
            Arc::new(SystemClock),
            Arc::new(UuidIdGenerator),
        );
        Self::new(Arc::new(supervisor))
    }

    /// 在本地端点提供服务，直到 `shutdown` 变为 true。
    pub async fn serve(
        self,
        endpoint: String,
        shutdown: watch::Receiver<bool>,
    ) -> Result<(), TerminalSessionError> {
        serve_endpoint(endpoint, Arc::new(self), shutdown).await
    }
}

/// 使用默认监督器运行终端守护进程。
pub async fn run_daemon(
    endpoint: String,
    shutdown: watch::Receiver<bool>,
) -> Result<(), TerminalSessionError> {
    TerminalDaemon::with_defaults()
        .serve(endpoint, shutdown)
        .await
}

async fn handle_connection<S>(
    stream: S,
    daemon: Arc<TerminalDaemon>,
) -> Result<(), TerminalSessionError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut framed = Framed::new(
        stream,
        LinesCodec::new_with_max_length(MAX_DAEMON_FRAME_BYTES),
    );
    while let Some(line) = framed.next().await {
        let line = line.map_err(|error| TerminalSessionError::Daemon(error.to_string()))?;
        let response = match serde_json::from_str::<DaemonRequest>(&line) {
            Ok(request) => dispatch(&daemon.supervisor, request).await,
            Err(error) => DaemonResponse {
                id: 0,
                result: None,
                error: Some(format!("终端守护进程请求解析失败：{error}")),
            },
        };
        let encoded = serde_json::to_string(&response)
            .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?;
        framed
            .send(encoded)
            .await
            .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?;
    }
    Ok(())
}

async fn dispatch(
    supervisor: &Arc<dyn TerminalSessionSupervisor>,
    request: DaemonRequest,
) -> DaemonResponse {
    let id = request.id;
    match execute(supervisor, &request.method, request.params).await {
        Ok(result) => DaemonResponse {
            id,
            result: Some(result),
            error: None,
        },
        Err(error) => DaemonResponse {
            id,
            result: None,
            error: Some(error.to_string()),
        },
    }
}

async fn execute(
    supervisor: &Arc<dyn TerminalSessionSupervisor>,
    method: &str,
    params: Value,
) -> Result<Value, TerminalSessionError> {
    match method {
        METHOD_PING => Ok(json!({ "pong": true })),
        METHOD_SPAWN => {
            let request: TerminalSpawnRequest = parse(params)?;
            to_json(supervisor.spawn(request).await?)
        }
        METHOD_WRITE => {
            let params: WriteParams = parse(params)?;
            let data = BASE64.decode(params.data_base64).map_err(|error| {
                TerminalSessionError::InvalidRequest(format!("输入 base64 非法：{error}"))
            })?;
            supervisor.write(&params.terminal_id, data).await?;
            Ok(json!({ "accepted": true }))
        }
        METHOD_READ => {
            let params: ReadParams = parse(params)?;
            let chunk = supervisor
                .read(
                    &params.terminal_id,
                    params.after_cursor,
                    params.max_bytes.unwrap_or(64 * 1024),
                )
                .await?;
            to_json(read_result(chunk))
        }
        METHOD_RESIZE => {
            let params: ResizeParams = parse(params)?;
            to_json(
                supervisor
                    .resize(&params.terminal_id, params.cols, params.rows)
                    .await?,
            )
        }
        METHOD_LIST => {
            let params: ListParams = parse(params)?;
            to_json(supervisor.list(params.session_id.as_deref()).await?)
        }
        METHOD_TERMINATE => {
            let params: TerminalIdParams = parse(params)?;
            let changed = supervisor.terminate(&params.terminal_id).await?;
            Ok(json!({ "changed": changed }))
        }
        METHOD_REMOVE => {
            let params: TerminalIdParams = parse(params)?;
            let removed = supervisor.remove(&params.terminal_id).await?;
            Ok(json!({ "removed": removed }))
        }
        other => Err(TerminalSessionError::InvalidRequest(format!(
            "未知终端守护进程方法：{other}"
        ))),
    }
}

fn parse<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, TerminalSessionError> {
    serde_json::from_value(params)
        .map_err(|error| TerminalSessionError::InvalidRequest(format!("参数非法：{error}")))
}

fn to_json<T: serde::Serialize>(value: T) -> Result<Value, TerminalSessionError> {
    serde_json::to_value(value).map_err(|error| TerminalSessionError::Daemon(error.to_string()))
}

fn read_result(chunk: TerminalOutputChunk) -> ReadResult {
    ReadResult {
        data_base64: BASE64.encode(chunk.data),
        next_cursor: chunk.next_cursor,
        total_bytes: chunk.total_bytes,
        truncated: chunk.truncated,
        status: chunk.status,
        exit_code: chunk.exit_code,
    }
}

#[cfg(unix)]
async fn serve_endpoint(
    endpoint: String,
    daemon: Arc<TerminalDaemon>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), TerminalSessionError> {
    use std::os::unix::fs::PermissionsExt;

    let path = std::path::Path::new(&endpoint);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
    }
    if path.exists() {
        std::fs::remove_file(path).map_err(|error| TerminalSessionError::Io(error.to_string()))?;
    }
    let listener = tokio::net::UnixListener::bind(path)
        .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            result = listener.accept() => {
                let (stream, _) = result.map_err(|error| TerminalSessionError::Io(error.to_string()))?;
                let daemon = Arc::clone(&daemon);
                tokio::spawn(async move {
                    let _ = handle_connection(stream, daemon).await;
                });
            }
        }
    }
    let _ = std::fs::remove_file(path);
    Ok(())
}

#[cfg(windows)]
async fn serve_endpoint(
    endpoint: String,
    daemon: Arc<TerminalDaemon>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), TerminalSessionError> {
    use tokio::net::windows::named_pipe::ServerOptions;

    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&endpoint)
        .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            result = server.connect() => {
                result.map_err(|error| TerminalSessionError::Io(error.to_string()))?;
                let connected = server;
                server = ServerOptions::new()
                    .create(&endpoint)
                    .map_err(|error| TerminalSessionError::Io(error.to_string()))?;
                let daemon = Arc::clone(&daemon);
                tokio::spawn(async move {
                    let _ = handle_connection(connected, daemon).await;
                });
            }
        }
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
async fn serve_endpoint(
    _endpoint: String,
    _daemon: Arc<TerminalDaemon>,
    _shutdown: watch::Receiver<bool>,
) -> Result<(), TerminalSessionError> {
    Err(TerminalSessionError::Io(
        "当前平台不支持终端守护进程".to_owned(),
    ))
}
