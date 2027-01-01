//! 受控 Sidecar 进程监督：握手、请求关联、超时、重启退避与优雅关闭。
//!
//! 协议复用换行分隔 JSON-RPC 2.0（`initialize`、`request`、`shutdown`），
//! 与第一方传输语义一致；外部进程的 stdout 仅用于协议帧，stderr 以 debug
//! 日志转发并脱敏（不主动记录正文）。

mod ports;
mod process;
mod process_io;
mod settings;
mod types;

pub use ports::SidecarSupervisor;
pub use process::ProcessSidecarSupervisor;
pub use settings::{
    DEFAULT_SIDECAR_HANDSHAKE_TIMEOUT_MS, DEFAULT_SIDECAR_MAX_RESTARTS,
    DEFAULT_SIDECAR_REQUEST_TIMEOUT_MS, DEFAULT_SIDECAR_RESTART_BACKOFF_MS,
    MAX_SIDECAR_HANDSHAKE_TIMEOUT_MS, MAX_SIDECAR_MAX_RESTARTS, MAX_SIDECAR_REQUEST_TIMEOUT_MS,
    MAX_SIDECAR_RESTART_BACKOFF_MS, SidecarSettings,
};
pub use types::{
    SIDECAR_PROTOCOL_VERSION, SidecarConfig, SidecarError, SidecarFuture, SidecarState,
    SidecarStatus,
};
