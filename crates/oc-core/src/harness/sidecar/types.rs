//! Sidecar 配置、状态、错误与异步结果类型。

use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

/// Sidecar 控制协议版本（开发期固定 0.1.0，与第一方协议一致）。
pub const SIDECAR_PROTOCOL_VERSION: &str = "0.1.0";
/// 关闭阶段等待子进程退出的宽限（毫秒）。
pub const SIDECAR_SHUTDOWN_GRACE_MS: u64 = 3_000;
/// 单个协议帧最大字节数。
pub const MAX_SIDECAR_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Sidecar 异步结果类型。
pub type SidecarFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 单个 Sidecar 的启动配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarConfig {
    /// 逻辑名称（用于日志与状态）。
    pub name: String,
    /// 可执行文件路径。
    pub program: String,
    /// 结构化参数列表。
    #[serde(default)]
    pub args: Vec<String>,
    /// 可选工作目录。
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    /// 附加环境变量。
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 握手超时（毫秒）。
    pub handshake_timeout_ms: u64,
    /// 单次请求超时（毫秒）。
    pub request_timeout_ms: u64,
    /// 请求遇到子进程退出时允许的最大自动重启次数。
    pub max_restarts: u32,
    /// 自动重启前的退避（毫秒）。
    pub restart_backoff_ms: u64,
}

impl SidecarConfig {
    /// 使用默认超时与重启策略构造配置。
    pub fn new(name: impl Into<String>, program: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            handshake_timeout_ms: super::settings::DEFAULT_SIDECAR_HANDSHAKE_TIMEOUT_MS,
            request_timeout_ms: super::settings::DEFAULT_SIDECAR_REQUEST_TIMEOUT_MS,
            max_restarts: super::settings::DEFAULT_SIDECAR_MAX_RESTARTS,
            restart_backoff_ms: super::settings::DEFAULT_SIDECAR_RESTART_BACKOFF_MS,
        }
    }

    /// 校验配置范围；无效配置在启动前失败，不静默修正。
    pub fn validate(&self) -> Result<(), SidecarError> {
        if self.name.trim().is_empty() {
            return Err(SidecarError::InvalidConfig(
                "Sidecar 名称不能为空".to_owned(),
            ));
        }
        if self.program.trim().is_empty() {
            return Err(SidecarError::InvalidConfig(
                "Sidecar program 不能为空".to_owned(),
            ));
        }
        if !(1..=super::settings::MAX_SIDECAR_HANDSHAKE_TIMEOUT_MS)
            .contains(&self.handshake_timeout_ms)
        {
            return Err(SidecarError::InvalidConfig(format!(
                "Sidecar handshake_timeout_ms 必须在 1..={} 之间",
                super::settings::MAX_SIDECAR_HANDSHAKE_TIMEOUT_MS
            )));
        }
        if !(1..=super::settings::MAX_SIDECAR_REQUEST_TIMEOUT_MS).contains(&self.request_timeout_ms)
        {
            return Err(SidecarError::InvalidConfig(format!(
                "Sidecar request_timeout_ms 必须在 1..={} 之间",
                super::settings::MAX_SIDECAR_REQUEST_TIMEOUT_MS
            )));
        }
        if self.max_restarts > super::settings::MAX_SIDECAR_MAX_RESTARTS {
            return Err(SidecarError::InvalidConfig(format!(
                "Sidecar max_restarts 不能超过 {}",
                super::settings::MAX_SIDECAR_MAX_RESTARTS
            )));
        }
        if self.restart_backoff_ms > super::settings::MAX_SIDECAR_RESTART_BACKOFF_MS {
            return Err(SidecarError::InvalidConfig(format!(
                "Sidecar restart_backoff_ms 不能超过 {}",
                super::settings::MAX_SIDECAR_RESTART_BACKOFF_MS
            )));
        }
        Ok(())
    }
}

/// Sidecar 生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SidecarState {
    /// 尚未启动或已正常停止。
    #[default]
    Stopped,
    /// 正在启动/握手。
    Starting,
    /// 已握手并可处理请求。
    Running,
    /// 启动或运行失败（可由后续请求触发有界重启）。
    Failed,
}

/// Sidecar 状态快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarStatus {
    /// 逻辑名称。
    pub name: String,
    /// 当前状态。
    pub state: SidecarState,
    /// 子进程 PID（存在时）。
    pub pid: Option<u32>,
    /// 已发生的自动重启次数。
    pub restarts: u32,
    /// 最近一次错误摘要（不含输入正文）。
    pub last_error: Option<String>,
}

/// Sidecar 错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SidecarError {
    /// 配置非法。
    #[error("Sidecar 配置无效：{0}")]
    InvalidConfig(String),
    /// 子进程不可用或已退出。
    #[error("Sidecar 不可用：{0}")]
    Unavailable(String),
    /// 请求/握手超时。
    #[error("Sidecar 超时：{0}")]
    Timeout(String),
    /// 协议帧或响应非法。
    #[error("Sidecar 协议错误：{0}")]
    Protocol(String),
    /// 对端返回 JSON-RPC 错误。
    #[error("Sidecar 返回错误（{code}）：{message}")]
    Remote {
        /// JSON-RPC 错误码。
        code: i64,
        /// 错误消息。
        message: String,
    },
    /// 本地 IO 错误。
    #[error("Sidecar IO 错误：{0}")]
    Io(String),
    /// 已显式关闭，禁止自动重启。
    #[error("Sidecar 已关闭")]
    ShutDown,
    /// 写入子进程输入失败（通常表示进程已退出）。
    #[error("Sidecar 输入通道已关闭：{0}")]
    InputClosed(String),
}
