//! 基于子进程的 Sidecar 监督器：行分隔 JSON-RPC、请求关联、超时与有界重启。

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};
use tokio::task::JoinHandle;

use super::ports::SidecarSupervisor;
use super::types::{
    MAX_SIDECAR_FRAME_BYTES, SIDECAR_PROTOCOL_VERSION, SIDECAR_SHUTDOWN_GRACE_MS, SidecarConfig,
    SidecarError, SidecarFuture, SidecarState, SidecarStatus,
};

type Pending = Arc<StdMutex<HashMap<u64, oneshot::Sender<Result<Value, SidecarError>>>>>;

struct Runtime {
    child: Child,
    stdin: ChildStdin,
    pending: Pending,
    reader: JoinHandle<()>,
    stderr: JoinHandle<()>,
}

/// 子进程 Sidecar 监督器。
pub struct ProcessSidecarSupervisor {
    config: SidecarConfig,
    next_id: AtomicU64,
    status: Arc<StdMutex<SidecarStatus>>,
    runtime: Mutex<Option<Runtime>>,
    stopped: AtomicBool,
}

impl ProcessSidecarSupervisor {
    /// 校验配置并创建（尚未启动的）监督器。
    pub fn new(config: SidecarConfig) -> Result<Self, SidecarError> {
        config.validate()?;
        let status = SidecarStatus {
            name: config.name.clone(),
            state: SidecarState::Stopped,
            pid: None,
            restarts: 0,
            last_error: None,
        };
        Ok(Self {
            config,
            next_id: AtomicU64::new(1),
            status: Arc::new(StdMutex::new(status)),
            runtime: Mutex::new(None),
            stopped: AtomicBool::new(false),
        })
    }

    /// 返回克隆的 Sidecar 配置。
    pub fn config(&self) -> &SidecarConfig {
        &self.config
    }

    fn snapshot(&self) -> SidecarStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn update_status(&self, update: impl FnOnce(&mut SidecarStatus)) {
        let mut guard = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        update(&mut guard);
    }

    async fn start_locked(
        &self,
        slot: &mut Option<Runtime>,
    ) -> Result<SidecarStatus, SidecarError> {
        if let Some(runtime) = slot.as_mut() {
            match runtime.child.try_wait() {
                Ok(None) => return Ok(self.snapshot()),
                _ => {
                    runtime.reader.abort();
                    runtime.stderr.abort();
                    *slot = None;
                }
            }
        }
        self.update_status(|status| {
            status.state = SidecarState::Starting;
            status.last_error = None;
        });
        let mut command = Command::new(&self.config.program);
        command
            .args(&self.config.args)
            .envs(&self.config.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(cwd) = &self.config.cwd {
            command.current_dir(cwd);
        }
        let mut child = command.spawn().map_err(|error| {
            self.fail(format!("启动失败：{error}"));
            SidecarError::Io(error.to_string())
        })?;
        let pid = child.id();
        let Some(stdin) = child.stdin.take() else {
            return Err(self.fail("子进程缺少 stdin".to_owned()));
        };
        let Some(stdout) = child.stdout.take() else {
            return Err(self.fail("子进程缺少 stdout".to_owned()));
        };
        let pending: Pending = Arc::new(StdMutex::new(HashMap::new()));
        let reader = spawn_reader(
            stdout,
            Arc::clone(&pending),
            Arc::clone(&self.status),
            self.config.name.clone(),
        );
        let stderr = spawn_stderr(child.stderr.take(), self.config.name.clone());
        let mut runtime = Runtime {
            child,
            stdin,
            pending,
            reader,
            stderr,
        };
        let handshake = json!({
            "protocolVersion": SIDECAR_PROTOCOL_VERSION,
            "clientInfo": { "name": "opencreative", "version": env!("CARGO_PKG_VERSION") }
        });
        let result = send_request(
            &mut runtime,
            &self.next_id,
            "initialize",
            handshake,
            self.config.handshake_timeout_ms,
        )
        .await;
        match result {
            Ok(_) => {
                *slot = Some(runtime);
                self.update_status(|status| {
                    status.state = SidecarState::Running;
                    status.pid = pid;
                    status.last_error = None;
                });
                Ok(self.snapshot())
            }
            Err(error) => {
                runtime.reader.abort();
                runtime.stderr.abort();
                let _ = runtime.child.kill().await;
                Err(self.fail(format!("握手失败：{error}")))
            }
        }
    }

    fn fail(&self, message: String) -> SidecarError {
        self.update_status(|status| {
            status.state = SidecarState::Failed;
            status.pid = None;
            status.last_error = Some(message.clone());
        });
        SidecarError::Unavailable(message)
    }

    async fn request_inner(&self, method: &str, params: Value) -> Result<Value, SidecarError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(SidecarError::ShutDown);
        }
        let mut guard = self.runtime.lock().await;
        let mut crashed = false;
        if let Some(runtime) = guard.as_mut() {
            if matches!(runtime.child.try_wait(), Ok(None)) {
                match send_request(
                    runtime,
                    &self.next_id,
                    method,
                    params.clone(),
                    self.config.request_timeout_ms,
                )
                .await
                {
                    Err(SidecarError::InputClosed(_)) => {
                        guard.take();
                        crashed = true;
                    }
                    other => return other,
                }
            } else {
                guard.take();
                crashed = true;
            }
        } else if self.snapshot().state == SidecarState::Failed {
            crashed = true;
        }
        let restarts = self.snapshot().restarts;
        if crashed && restarts >= self.config.max_restarts {
            return Err(SidecarError::Unavailable(format!(
                "Sidecar {} 已退出且重启次数耗尽（{}）",
                self.config.name, self.config.max_restarts
            )));
        }
        if crashed && self.config.restart_backoff_ms > 0 {
            tokio::time::sleep(Duration::from_millis(self.config.restart_backoff_ms)).await;
        }
        if crashed {
            self.update_status(|status| status.restarts = status.restarts.saturating_add(1));
        }
        self.start_locked(&mut guard).await?;
        let Some(runtime) = guard.as_mut() else {
            return Err(SidecarError::Unavailable("Sidecar 未启动".to_owned()));
        };
        send_request(
            runtime,
            &self.next_id,
            method,
            params,
            self.config.request_timeout_ms,
        )
        .await
    }
}

fn spawn_reader(
    stdout: tokio::process::ChildStdout,
    pending: Pending,
    status: Arc<StdMutex<SidecarStatus>>,
    name: String,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.len() > MAX_SIDECAR_FRAME_BYTES {
                tracing::warn!(sidecar = %name, "Sidecar 输出帧超限，忽略");
                continue;
            }
            match serde_json::from_str::<ResponseFrame>(&line) {
                Ok(frame) => deliver(&pending, frame),
                Err(_) => {
                    tracing::debug!(sidecar = %name, bytes = line.len(), "Sidecar 非协议输出已忽略");
                }
            }
        }
        fail_pending(&pending, "Sidecar 进程已退出");
        let mut guard = status.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.state == SidecarState::Running {
            guard.state = SidecarState::Failed;
            guard.pid = None;
            guard.last_error = Some("Sidecar 进程已退出".to_owned());
        }
    })
}

fn spawn_stderr(stderr: Option<tokio::process::ChildStderr>, name: String) -> JoinHandle<()> {
    tokio::spawn(async move {
        let Some(stderr) = stderr else {
            return;
        };
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            // 外部进程输出可能包含敏感内容，只记录长度用于诊断。
            tracing::debug!(sidecar = %name, bytes = line.len(), "Sidecar stderr 输出");
        }
    })
}

#[derive(Deserialize)]
struct ResponseFrame {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    result: Option<Value>,
    #[serde(default)]
    error: Option<ErrorBody>,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: i64,
    message: String,
}

fn deliver(pending: &Pending, frame: ResponseFrame) {
    let Some(id) = frame.id else {
        return;
    };
    let Some(sender) = pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id)
    else {
        return;
    };
    let result = match (frame.result, frame.error) {
        (_, Some(error)) => Err(SidecarError::Remote {
            code: error.code,
            message: error.message,
        }),
        (Some(result), None) => Ok(result),
        (None, None) => Err(SidecarError::Protocol("Sidecar 响应缺少 result".to_owned())),
    };
    let _ = sender.send(result);
}

fn fail_pending(pending: &Pending, message: &str) {
    let drained: Vec<_> = pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .drain()
        .map(|(_, sender)| sender)
        .collect();
    for sender in drained {
        let _ = sender.send(Err(SidecarError::Unavailable(message.to_owned())));
    }
}

async fn send_request(
    runtime: &mut Runtime,
    next_id: &AtomicU64,
    method: &str,
    params: Value,
    timeout_ms: u64,
) -> Result<Value, SidecarError> {
    let id = next_id.fetch_add(1, Ordering::Relaxed);
    let frame = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    let mut line =
        serde_json::to_vec(&frame).map_err(|error| SidecarError::Protocol(error.to_string()))?;
    line.push(b'\n');
    let (sender, receiver) = oneshot::channel();
    runtime
        .pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id, sender);
    if let Err(error) = runtime.stdin.write_all(&line).await {
        runtime
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        return Err(SidecarError::InputClosed(format!(
            "写入 Sidecar 失败：{error}"
        )));
    }
    if let Err(error) = runtime.stdin.flush().await {
        runtime
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        return Err(SidecarError::InputClosed(format!(
            "刷新 Sidecar 输入失败：{error}"
        )));
    }
    match tokio::time::timeout(Duration::from_millis(timeout_ms.max(1)), receiver).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(SidecarError::Unavailable("Sidecar 响应通道关闭".to_owned())),
        Err(_) => {
            runtime
                .pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            Err(SidecarError::Timeout(format!(
                "Sidecar 请求 {method} 超过 {timeout_ms}ms"
            )))
        }
    }
}

impl SidecarSupervisor for ProcessSidecarSupervisor {
    fn start(&self) -> SidecarFuture<'_, Result<SidecarStatus, SidecarError>> {
        Box::pin(async move {
            self.stopped.store(false, Ordering::Release);
            let mut guard = self.runtime.lock().await;
            self.start_locked(&mut guard).await
        })
    }

    fn request(
        &self,
        method: &str,
        params: Value,
    ) -> SidecarFuture<'_, Result<Value, SidecarError>> {
        let method = method.to_owned();
        Box::pin(async move { self.request_inner(&method, params).await })
    }

    fn shutdown(&self) -> SidecarFuture<'_, Result<(), SidecarError>> {
        Box::pin(async move {
            self.stopped.store(true, Ordering::Release);
            let mut guard = self.runtime.lock().await;
            if let Some(mut runtime) = guard.take() {
                let _ = send_request(
                    &mut runtime,
                    &self.next_id,
                    "shutdown",
                    json!({}),
                    self.config
                        .request_timeout_ms
                        .min(SIDECAR_SHUTDOWN_GRACE_MS),
                )
                .await;
                let _ = runtime.stdin.shutdown().await;
                let grace = Duration::from_millis(SIDECAR_SHUTDOWN_GRACE_MS);
                if tokio::time::timeout(grace, runtime.child.wait())
                    .await
                    .is_err()
                {
                    let _ = runtime.child.kill().await;
                }
                fail_pending(&runtime.pending, "Sidecar 已关闭");
                runtime.reader.abort();
                runtime.stderr.abort();
            }
            self.update_status(|status| {
                status.state = SidecarState::Stopped;
                status.pid = None;
            });
            Ok(())
        })
    }

    fn status(&self) -> SidecarStatus {
        self.snapshot()
    }
}

impl Drop for ProcessSidecarSupervisor {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.runtime.try_lock()
            && let Some(runtime) = guard.as_mut()
        {
            let _ = runtime.child.start_kill();
        }
    }
}
