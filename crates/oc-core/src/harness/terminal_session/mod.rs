//! 持久终端会话：后台 PTY、多会话终端、游标增量读取与跨重启守护进程。
//!
//! 本目录装配：
//! - `types.rs`/`ports.rs`：会话 DTO、错误与 [`TerminalSessionSupervisor`] 端口；
//! - `ring.rs`：有界滚动缓冲与绝对字节游标；
//! - `in_process.rs`：进程内多会话 PTY 监督器（`portable-pty` + 命名 IO 线程）；
//! - `daemon_protocol.rs`/`daemon.rs`：独立守护进程的行分隔 JSON 协议与服务器；
//! - `client.rs`：Core 重启后可重新连接的守护进程客户端。
//!
//! 默认实现为进程内监督器；当 Core 以守护进程模式启动时，会话由独立
//! `oc-pty-daemon` 持有，Core 重启后通过同一本地端点重新附着仍存活的终端。

mod client;
mod daemon;
mod daemon_protocol;
mod endpoint;
mod in_process;
mod ports;
mod ring;
mod types;

pub use client::DaemonTerminalSessionSupervisor;
pub use daemon::{TerminalDaemon, run_daemon};
pub use endpoint::{default_daemon_endpoint, spawn_daemon_process};
pub use in_process::InProcessTerminalSessionSupervisor;
pub use ports::TerminalSessionSupervisor;
pub use ring::OutputRing;
pub use types::{
    DEFAULT_TERMINAL_SESSION_SCROLLBACK_BYTES, MAX_TERMINAL_SESSION_SCROLLBACK_BYTES,
    MAX_TERMINAL_SESSIONS, MAX_TERMINAL_WRITE_BYTES, MIN_TERMINAL_SESSION_SCROLLBACK_BYTES,
    TerminalFuture, TerminalOutputChunk, TerminalSessionError, TerminalSessionInfo,
    TerminalSessionStatus, TerminalSpawnRequest,
};
