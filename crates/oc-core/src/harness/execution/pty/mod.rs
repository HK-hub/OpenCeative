//! PTY 执行后端：复用 `portable-pty` 跨平台终端，负责命令构造与安全启动。
//!
//! 阻塞 IO 在命名 OS 线程中运行（见 [`io`]），终端查询由 `vt100` 回调应答（见
//! [`query`]），句柄生命周期见 [`handle::PtyHandle`]。启动过程串行化，规避 macOS
//! 并发 `openpty` 失败与 Unix fork 期间共享状态竞态。

mod handle;
mod io;
mod query;
mod terminate;

use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use portable_pty::{Child, CommandBuilder, PtyPair, PtySize};
use tokio::sync::{mpsc, oneshot};

use super::types::{ExecutionEnvironmentError, ExecutionMode, ExecutionRequest, TerminalSize};

const DEFAULT_TERM: &str = "xterm-256color";
const DEFAULT_COLORTERM: &str = "truecolor";
const ENV_TERM: &str = "TERM";
const ENV_COLORTERM: &str = "COLORTERM";
const TERMINAL_IDENTITY_EXACT: &[&str] = &[
    "WT_SESSION",
    "WT_PROFILE_ID",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TERMINAL_EMULATOR",
    "VTE_VERSION",
    "TMUX",
    "TMUX_PANE",
    "STY",
    "VSCODE_INJECTION",
    "VSCODE_IPC_HOOK_CLI",
    "VSCODE_SHELL_INTEGRATION",
    "VSCODE_NONCE",
];
const TERMINAL_IDENTITY_PREFIXES: &[&str] = &[
    "WARP_", "ITERM_", "KITTY_", "KONSOLE_", "WEZTERM_", "GHOSTTY_", "VSCODE_",
];

static SPAWN_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(in crate::harness::execution) use handle::PtyHandle;
pub(crate) use query::TerminalQueryModel;

/// 当前平台是否支持 PTY。
pub(super) fn is_supported() -> bool {
    cfg!(any(unix, windows))
}

/// 在 PTY 中启动请求命令。
pub(super) fn spawn(request: ExecutionRequest) -> Result<PtyHandle, ExecutionEnvironmentError> {
    let size = match request.mode {
        ExecutionMode::Pty(size) => size,
        ExecutionMode::Pipe => {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "PTY 句柄需要 Pty 执行模式".to_owned(),
            ));
        }
    };
    let command = build_command(&request);
    let _guard = spawn_lock();
    let pair = portable_pty::native_pty_system()
        .openpty(to_pty_size(size))
        .map_err(map_pty_error)?;
    let PtyPair { slave, master } = pair;
    // 先取 reader/writer 再 spawn：两者都可能失败，避免失败后留下无法回收的子进程。
    let reader = master.try_clone_reader().map_err(map_pty_error)?;
    let writer = master.take_writer().map_err(map_pty_error)?;
    let mut child = slave.spawn_command(command).map_err(map_pty_error)?;
    #[cfg(unix)]
    let pgid = child
        .process_id()
        .and_then(|process_id| i32::try_from(process_id).ok());
    #[cfg(windows)]
    let slave = Some(slave);
    #[cfg(not(windows))]
    drop(slave);
    drop(_guard);
    let killer = child.clone_killer();
    let stopped = Arc::new(AtomicBool::new(false));
    let (writer_tx, writer_rx) = mpsc::channel(io::WRITER_QUEUE_CAPACITY);
    let output = Arc::new(Mutex::new(io::CapturedOutput::default()));
    let queries = Arc::new(Mutex::new(query::TerminalQueryModel::new(
        size,
        writer_tx.clone(),
        Arc::clone(&stopped),
    )));
    let (reader_done_tx, reader_done_rx) = oneshot::channel();
    if let Err(error) = io::spawn_writer(writer_rx, writer) {
        cleanup_child(&mut child);
        return Err(map_pty_error(error));
    }
    let reader_result = io::spawn_reader(
        reader,
        Arc::clone(&output),
        Arc::clone(&queries),
        Arc::clone(&stopped),
        request.max_output_bytes,
        reader_done_tx,
    );
    if let Err(error) = reader_result {
        cleanup_child(&mut child);
        return Err(map_pty_error(error));
    }
    Ok(PtyHandle::new(handle::PtyParts {
        child,
        master,
        killer,
        writer_tx,
        reader_done: reader_done_rx,
        queries,
        output,
        stopped,
        timeout_ms: request.timeout_ms,
        #[cfg(unix)]
        pgid,
        #[cfg(windows)]
        slave,
    }))
}

fn spawn_lock() -> std::sync::MutexGuard<'static, ()> {
    SPAWN_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn cleanup_child(child: &mut Box<dyn Child + Send + Sync>) {
    let _ = child.kill();
    let _ = child.wait();
}

fn build_command(request: &ExecutionRequest) -> CommandBuilder {
    terminal_command(&request.program, &request.args, &request.cwd)
}

/// 构造并净化 PTY 终端命令（供持久终端会话复用同一环境净化规则）。
pub(crate) fn terminal_command(program: &str, args: &[String], cwd: &Path) -> CommandBuilder {
    let mut command = CommandBuilder::new(program);
    command.cwd(cwd);
    command.args(args);
    sanitize_terminal_environment(&mut command);
    command
}

fn sanitize_terminal_environment(command: &mut CommandBuilder) {
    for key in TERMINAL_IDENTITY_EXACT {
        command.env_remove(key);
    }
    for (key, _) in std::env::vars_os() {
        if is_terminal_identity_var(&key) {
            command.env_remove(&key);
        }
    }
    command.env(ENV_TERM, DEFAULT_TERM);
    command.env(ENV_COLORTERM, DEFAULT_COLORTERM);
}

fn is_terminal_identity_var(key: &OsString) -> bool {
    key.to_str().is_some_and(|name| {
        let upper = name.to_ascii_uppercase();
        TERMINAL_IDENTITY_PREFIXES
            .iter()
            .any(|prefix| upper.starts_with(prefix))
    })
}

fn to_pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn map_pty_error(error: impl std::fmt::Display) -> ExecutionEnvironmentError {
    ExecutionEnvironmentError::Io(error.to_string())
}
