//! 终端守护进程客户端：Core 重启后通过本地端点重新附着到仍存活的 PTY 会话。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Mutex;
use tokio_util::codec::{Framed, LinesCodec};

use super::daemon_protocol::{
    DaemonRequest, DaemonResponse, ListParams, MAX_DAEMON_FRAME_BYTES, METHOD_LIST, METHOD_PING,
    METHOD_READ, METHOD_REMOVE, METHOD_RESIZE, METHOD_SPAWN, METHOD_TERMINATE, METHOD_WRITE,
    ReadParams, ReadResult, ResizeParams, TerminalIdParams, WriteParams,
};
use super::ports::TerminalSessionSupervisor;
use super::types::{
    TerminalFuture, TerminalOutputChunk, TerminalSessionError, TerminalSessionInfo,
    TerminalSpawnRequest,
};

const CALL_TIMEOUT: Duration = Duration::from_secs(10);
const SPAWN_RETRY_TIMEOUT: Duration = Duration::from_secs(5);
const SPAWN_RETRY_INTERVAL: Duration = Duration::from_millis(50);
#[cfg(windows)]
const DAEMON_BINARY_NAME: &str = "oc-pty-daemon.exe";
#[cfg(not(windows))]
const DAEMON_BINARY_NAME: &str = "oc-pty-daemon";

/// 本地传输流（Unix domain socket 或 Windows 命名管道）。
enum TransportStream {
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
    #[cfg(windows)]
    Pipe(tokio::net::windows::named_pipe::NamedPipeClient),
}

impl AsyncRead for TransportStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_read(cx, buf),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for TransportStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_write(cx, buf),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_flush(cx),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_shutdown(cx),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

type Connection = Framed<TransportStream, LinesCodec>;

/// 守护进程模式终端监督器；连接断开时自动重连同一本地端点。
pub struct DaemonTerminalSessionSupervisor {
    endpoint: String,
    connection: Mutex<Option<Connection>>,
    next_id: AtomicU64,
}

impl DaemonTerminalSessionSupervisor {
    /// 连接已运行的终端守护进程，并通过 ping 验证连通性。
    pub async fn connect(endpoint: impl Into<String>) -> Result<Self, TerminalSessionError> {
        let supervisor = Self {
            endpoint: endpoint.into(),
            connection: Mutex::new(None),
            next_id: AtomicU64::new(1),
        };
        supervisor.call(METHOD_PING, json!({})).await?;
        Ok(supervisor)
    }

    /// 连接守护进程；不存在时尝试启动同目录的 `oc-pty-daemon` 可执行文件。
    pub async fn connect_or_spawn(
        endpoint: impl Into<String>,
    ) -> Result<Self, TerminalSessionError> {
        let endpoint = endpoint.into();
        if let Ok(supervisor) = Self::connect(endpoint.clone()).await {
            return Ok(supervisor);
        }
        if !spawn_daemon_process(&endpoint) {
            return Err(TerminalSessionError::Daemon(format!(
                "无法连接终端守护进程且未找到可执行文件：{endpoint}"
            )));
        }
        let deadline = tokio::time::Instant::now() + SPAWN_RETRY_TIMEOUT;
        loop {
            match Self::connect(endpoint.clone()).await {
                Ok(supervisor) => return Ok(supervisor),
                Err(error) if tokio::time::Instant::now() >= deadline => return Err(error),
                Err(_) => tokio::time::sleep(SPAWN_RETRY_INTERVAL).await,
            }
        }
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, TerminalSessionError> {
        let mut guard = self.connection.lock().await;
        let request = DaemonRequest {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            method: method.to_owned(),
            params,
        };
        let line = serde_json::to_string(&request)
            .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?;
        if let Some(connection) = guard.as_mut()
            && let Ok(response) = exchange(connection, &line).await
        {
            return interpret(response);
        }
        let mut connection = connect_transport(&self.endpoint).await?;
        let response = exchange(&mut connection, &line).await?;
        *guard = Some(connection);
        interpret(response)
    }
}

async fn connect_transport(endpoint: &str) -> Result<Connection, TerminalSessionError> {
    let codec = LinesCodec::new_with_max_length(MAX_DAEMON_FRAME_BYTES);
    #[cfg(unix)]
    let stream = TransportStream::Unix(
        tokio::net::UnixStream::connect(endpoint)
            .await
            .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
    );
    #[cfg(windows)]
    let stream = TransportStream::Pipe(
        tokio::net::windows::named_pipe::ClientOptions::new()
            .open(endpoint)
            .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
    );
    Ok(Framed::new(stream, codec))
}

async fn exchange(
    connection: &mut Connection,
    line: &str,
) -> Result<DaemonResponse, TerminalSessionError> {
    tokio::time::timeout(CALL_TIMEOUT, connection.send(line.to_owned()))
        .await
        .map_err(|_| TerminalSessionError::Daemon("终端守护进程写入超时".to_owned()))?
        .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?;
    let line = tokio::time::timeout(CALL_TIMEOUT, connection.next())
        .await
        .map_err(|_| TerminalSessionError::Daemon("终端守护进程响应超时".to_owned()))?
        .ok_or_else(|| TerminalSessionError::Daemon("终端守护进程连接已关闭".to_owned()))?
        .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?;
    serde_json::from_str(&line)
        .map_err(|error| TerminalSessionError::Daemon(format!("终端守护进程响应非法：{error}")))
}

fn interpret(response: DaemonResponse) -> Result<Value, TerminalSessionError> {
    match (response.result, response.error) {
        (_, Some(error)) => Err(TerminalSessionError::Daemon(error)),
        (Some(result), None) => Ok(result),
        (None, None) => Err(TerminalSessionError::Daemon(
            "终端守护进程返回空响应".to_owned(),
        )),
    }
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T, TerminalSessionError> {
    serde_json::from_value(value)
        .map_err(|error| TerminalSessionError::Daemon(format!("响应解析失败：{error}")))
}

/// 计算默认守护进程端点：Unix 为应用数据目录下的 socket，Windows 为按目录哈希隔离的命名管道。
pub fn default_daemon_endpoint(app_data_dir: &Path) -> String {
    #[cfg(unix)]
    {
        app_data_dir
            .join("pty-daemon.sock")
            .to_string_lossy()
            .into_owned()
    }
    #[cfg(windows)]
    {
        let mut hasher = DefaultHasher::new();
        app_data_dir.hash(&mut hasher);
        format!(r"\\.\pipe\opencreative-pty-{:x}", hasher.finish())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = app_data_dir;
        String::new()
    }
}

/// 尝试启动同目录的终端守护进程可执行文件；成功发起进程返回 true。
pub fn spawn_daemon_process(endpoint: &str) -> bool {
    let Some(binary) = daemon_binary() else {
        return false;
    };
    let mut command = std::process::Command::new(binary);
    command
        .arg("--endpoint")
        .arg(endpoint)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn().is_ok()
}

fn daemon_binary() -> Option<PathBuf> {
    let current = std::env::current_exe().ok()?;
    let directory = current.parent()?;
    let candidate = directory.join(DAEMON_BINARY_NAME);
    candidate.is_file().then_some(candidate)
}

impl TerminalSessionSupervisor for DaemonTerminalSessionSupervisor {
    fn spawn(
        &self,
        request: TerminalSpawnRequest,
    ) -> TerminalFuture<'_, Result<TerminalSessionInfo, TerminalSessionError>> {
        Box::pin(async move {
            let value = serde_json::to_value(&request)
                .map_err(|error| TerminalSessionError::InvalidRequest(error.to_string()))?;
            decode(self.call(METHOD_SPAWN, value).await?)
        })
    }

    fn write(
        &self,
        terminal_id: &str,
        data: Vec<u8>,
    ) -> TerminalFuture<'_, Result<(), TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            self.call(
                METHOD_WRITE,
                serde_json::to_value(WriteParams {
                    terminal_id,
                    data_base64: BASE64.encode(data),
                })
                .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
            )
            .await
            .map(|_| ())
        })
    }

    fn read(
        &self,
        terminal_id: &str,
        after_cursor: Option<u64>,
        max_bytes: usize,
    ) -> TerminalFuture<'_, Result<TerminalOutputChunk, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let value = self
                .call(
                    METHOD_READ,
                    serde_json::to_value(ReadParams {
                        terminal_id,
                        after_cursor,
                        max_bytes: Some(max_bytes),
                    })
                    .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
                )
                .await?;
            let result: ReadResult = decode(value)?;
            let data = BASE64.decode(result.data_base64).map_err(|error| {
                TerminalSessionError::Daemon(format!("输出 base64 非法：{error}"))
            })?;
            Ok(TerminalOutputChunk {
                data,
                next_cursor: result.next_cursor,
                total_bytes: result.total_bytes,
                truncated: result.truncated,
                status: result.status,
                exit_code: result.exit_code,
            })
        })
    }

    fn resize(
        &self,
        terminal_id: &str,
        cols: u16,
        rows: u16,
    ) -> TerminalFuture<'_, Result<TerminalSessionInfo, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let value = self
                .call(
                    METHOD_RESIZE,
                    serde_json::to_value(ResizeParams {
                        terminal_id,
                        cols,
                        rows,
                    })
                    .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
                )
                .await?;
            decode(value)
        })
    }

    fn list(
        &self,
        session_id: Option<&str>,
    ) -> TerminalFuture<'_, Result<Vec<TerminalSessionInfo>, TerminalSessionError>> {
        let session_id = session_id.map(str::to_owned);
        Box::pin(async move {
            let value = self
                .call(
                    METHOD_LIST,
                    serde_json::to_value(ListParams { session_id })
                        .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
                )
                .await?;
            decode(value)
        })
    }

    fn terminate(
        &self,
        terminal_id: &str,
    ) -> TerminalFuture<'_, Result<bool, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let value = self
                .call(
                    METHOD_TERMINATE,
                    serde_json::to_value(TerminalIdParams { terminal_id })
                        .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
                )
                .await?;
            decode::<ChangedResult>(value).map(|result| result.changed)
        })
    }

    fn remove(&self, terminal_id: &str) -> TerminalFuture<'_, Result<bool, TerminalSessionError>> {
        let terminal_id = terminal_id.to_owned();
        Box::pin(async move {
            let value = self
                .call(
                    METHOD_REMOVE,
                    serde_json::to_value(TerminalIdParams { terminal_id })
                        .map_err(|error| TerminalSessionError::Daemon(error.to_string()))?,
                )
                .await?;
            decode::<RemovedResult>(value).map(|result| result.removed)
        })
    }
}

#[derive(serde::Deserialize)]
struct ChangedResult {
    changed: bool,
}

#[derive(serde::Deserialize)]
struct RemovedResult {
    removed: bool,
}
