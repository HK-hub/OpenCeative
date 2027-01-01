//! 基于子进程的 Sidecar 监督器：行分隔 JSON-RPC、请求关联、超时与有界重启。

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};
use tokio::task::JoinHandle;

use super::ports::SidecarSupervisor;
use super::process_io::{Pending, fail_pending, spawn_reader, spawn_stderr};
use super::types::{
    SIDECAR_PROTOCOL_VERSION, SIDECAR_SHUTDOWN_GRACE_MS, SidecarConfig, SidecarError,
    SidecarFuture, SidecarState, SidecarStatus,
};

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
