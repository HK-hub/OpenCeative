//! PTY 执行后端：复用 `portable-pty` 跨平台终端，负责启动与命令构造。
//!
//! 句柄生命周期见 [`handle::PtyHandle`]；无头终端查询应答与输入归一化见
//! [`io`] 与 [`query`]，确保 Windows ConPTY 能在没有真实终端模拟器时正常执行。

mod handle;
mod io;
mod query;

use portable_pty::{CommandBuilder, PtyPair, PtySize};

use super::types::{ExecutionEnvironmentError, ExecutionMode, ExecutionRequest, TerminalSize};

const DEFAULT_TERM: &str = "xterm-256color";

pub(in crate::harness::execution) use handle::PtyHandle;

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
    let pair = portable_pty::native_pty_system()
        .openpty(to_pty_size(size))
        .map_err(map_pty_error)?;
    let command = build_command(&request);
    let PtyPair { slave, master } = pair;
    let child = slave.spawn_command(command).map_err(map_pty_error)?;
    let killer = child.clone_killer();
    let reader = master.try_clone_reader().map_err(map_pty_error)?;
    let writer = master.take_writer().map_err(map_pty_error)?;
    #[cfg(unix)]
    let pgid = child
        .process_id()
        .and_then(|process_id| i32::try_from(process_id).ok());
    #[cfg(windows)]
    let slave = Some(slave);
    #[cfg(not(windows))]
    drop(slave);
    let (writer_tx, writer_rx) = tokio::sync::mpsc::channel(io::WRITER_QUEUE_CAPACITY);
    tokio::task::spawn_blocking(move || io::run_writer(writer_rx, writer));
    let output = std::sync::Arc::new(std::sync::Mutex::new(io::CapturedOutput::default()));
    let reader_output = std::sync::Arc::clone(&output);
    let reader_writer = writer_tx.clone();
    let max_output_bytes = request.max_output_bytes;
    let reader_task = tokio::task::spawn_blocking(move || {
        io::run_reader(reader, reader_output, reader_writer, max_output_bytes);
    });
    Ok(PtyHandle::new(handle::PtyParts {
        child,
        master,
        killer,
        writer_tx,
        reader: reader_task,
        output,
        timeout_ms: request.timeout_ms,
        #[cfg(unix)]
        pgid,
        #[cfg(windows)]
        slave,
    }))
}

fn build_command(request: &ExecutionRequest) -> CommandBuilder {
    let mut command = CommandBuilder::new(&request.program);
    command.cwd(&request.cwd);
    command.args(&request.args);
    if std::env::var_os("TERM").is_none_or(|value| value.is_empty()) {
        command.env("TERM", DEFAULT_TERM);
    }
    command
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
