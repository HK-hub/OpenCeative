//! Sidecar 子进程 IO 辅助：stdout 响应路由、stderr 长度日志与待响应清理。

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::types::{MAX_SIDECAR_FRAME_BYTES, SidecarError, SidecarState, SidecarStatus};

pub(super) type Pending = Arc<StdMutex<HashMap<u64, oneshot::Sender<Result<Value, SidecarError>>>>>;

pub(super) fn spawn_reader(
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

pub(super) fn spawn_stderr(
    stderr: Option<tokio::process::ChildStderr>,
    name: String,
) -> JoinHandle<()> {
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

pub(super) fn fail_pending(pending: &Pending, message: &str) {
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
