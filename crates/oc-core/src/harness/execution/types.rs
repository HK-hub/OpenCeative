//! 执行环境数据类型、错误与执行句柄。

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio::time::timeout;

const KIND_NATIVE: &str = "native";
const KIND_SANDBOXED: &str = "sandboxed";

/// 取消信号类型；后续可替换为跨服务 CancelToken 抽象。
pub type CancelToken = watch::Receiver<bool>;

/// 执行环境异步结果类型。
pub type ExecutionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 执行环境种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionEnvironmentKind {
    /// 真实本机环境（默认）。
    Native,
    /// 受控沙箱环境。
    Sandboxed,
}

impl ExecutionEnvironmentKind {
    /// 转为配置值字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => KIND_NATIVE,
            Self::Sandboxed => KIND_SANDBOXED,
        }
    }

    /// 从配置值解析环境种类。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            KIND_NATIVE => Some(Self::Native),
            KIND_SANDBOXED => Some(Self::Sandboxed),
            _ => None,
        }
    }
}

/// 执行环境能力声明；调用方据此判断隔离能力与是否可用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionCapabilities {
    /// 环境种类。
    pub kind: ExecutionEnvironmentKind,
    /// 当前环境是否可用。
    pub available: bool,
    /// 是否提供进程隔离。
    pub process_isolation: bool,
    /// 是否提供文件系统隔离。
    pub filesystem_isolation: bool,
    /// 是否提供网络隔离。
    pub network_isolation: bool,
    /// 是否支持 PTY。
    pub pty_supported: bool,
}

/// 一次执行请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionRequest {
    /// 可执行文件。
    pub program: String,
    /// 参数列表。
    pub args: Vec<String>,
    /// 工作目录。
    pub cwd: PathBuf,
    /// 超时时间（毫秒）。
    pub timeout_ms: u64,
}

/// 已校验、可执行的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedExecution {
    /// 校验后的请求内容。
    pub request: ExecutionRequest,
}

/// 命令执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutput {
    /// 是否成功退出。
    pub success: bool,
    /// 退出码。
    pub exit_code: Option<i32>,
    /// 标准输出。
    pub stdout: String,
    /// 标准错误。
    pub stderr: String,
}

/// 执行环境错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExecutionEnvironmentError {
    /// 请求参数无效。
    #[error("执行请求无效：{0}")]
    InvalidRequest(String),
    /// 环境不可用（如 sandboxed 尚未实现）。
    #[error("执行环境不可用：{0}")]
    Unavailable(String),
    /// 未知环境种类。
    #[error("未知执行环境：{0}")]
    UnknownEnvironment(String),
    /// 执行 I/O 错误。
    #[error("执行 I/O 错误：{0}")]
    Io(String),
    /// 执行超时。
    #[error("命令执行超时（{0}ms）")]
    Timeout(u64),
    /// 执行被取消。
    #[error("命令执行已取消")]
    Cancelled,
}

/// 正在运行或已启动的执行句柄。
#[derive(Debug)]
pub struct ExecutionHandle {
    child: tokio::process::Child,
    timeout_ms: u64,
}

impl ExecutionHandle {
    pub(super) fn new(child: tokio::process::Child, timeout_ms: u64) -> Self {
        Self { child, timeout_ms }
    }

    /// 等待命令结束；支持超时与取消，取消/超时会杀掉进程。
    pub async fn wait(
        self,
        cancel: CancelToken,
    ) -> Result<ExecutionOutput, ExecutionEnvironmentError> {
        let timeout_ms = self.timeout_ms;
        let mut cancel = cancel;
        if *cancel.borrow() {
            return Err(ExecutionEnvironmentError::Cancelled);
        }
        let output_future = self.child.wait_with_output();
        tokio::pin!(output_future);
        tokio::select! {
            _ = cancel.changed() => Err(ExecutionEnvironmentError::Cancelled),
            result = timeout(Duration::from_millis(timeout_ms), output_future) => {
                match result {
                    Err(_) => Err(ExecutionEnvironmentError::Timeout(timeout_ms)),
                    Ok(Err(error)) => Err(ExecutionEnvironmentError::Io(error.to_string())),
                    Ok(Ok(output)) => Ok(ExecutionOutput {
                        success: output.status.success(),
                        exit_code: output.status.code(),
                        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                    }),
                }
            }
        }
    }

    /// 主动终止已启动的进程。
    pub fn terminate(&mut self) -> Result<(), ExecutionEnvironmentError> {
        self.child
            .start_kill()
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
    }
}
