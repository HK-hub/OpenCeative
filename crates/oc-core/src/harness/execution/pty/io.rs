//! PTY 阻塞读写桥接：命名 OS 线程、有界输出捕获、退出等待与 Windows 输入归一化。
//!
//! 阻塞 IO 全部放在独立线程，避免占用 Tokio 阻塞池或让 Runtime 关闭等待挂死线程；
//! 线程在 teardown 时直接 detach，由关闭 PTY/伪控制台使 read/write 自然返回。

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use portable_pty::Child;
use tokio::sync::{mpsc, oneshot};

use super::query::TerminalQueryModel;

pub(super) const WRITER_QUEUE_CAPACITY: usize = 16;
#[cfg(windows)]
pub(super) const CLOSE_THREAD_NAME: &str = "oc-pty-close";
const READER_THREAD_NAME: &str = "oc-pty-reader";
const WRITER_THREAD_NAME: &str = "oc-pty-writer";
const WAITER_THREAD_NAME: &str = "oc-pty-wait";
const READ_BUFFER_BYTES: usize = 8 * 1024;
const TRUNCATION_NOTICE: &str = "\n[PTY 输出已截断：超过配置上限的字节已丢弃]\n";

pub(super) type WaitResult = Result<portable_pty::ExitStatus, String>;

#[derive(Debug, Default)]
pub(super) struct CapturedOutput {
    bytes: Vec<u8>,
    truncated: bool,
}

pub(super) fn spawn_writer(
    rx: mpsc::Receiver<Vec<u8>>,
    writer: Box<dyn Write + Send>,
) -> io::Result<()> {
    thread::Builder::new()
        .name(WRITER_THREAD_NAME.to_owned())
        .spawn(move || run_writer(rx, writer))
        .map(|_| ())
}

pub(super) fn spawn_reader(
    reader: Box<dyn Read + Send>,
    output: Arc<Mutex<CapturedOutput>>,
    queries: Arc<Mutex<TerminalQueryModel>>,
    stopped: Arc<AtomicBool>,
    max_output_bytes: usize,
    done: oneshot::Sender<()>,
) -> io::Result<()> {
    thread::Builder::new()
        .name(READER_THREAD_NAME.to_owned())
        .spawn(move || {
            run_reader(reader, &output, &queries, &stopped, max_output_bytes);
            let _ = done.send(());
        })
        .map(|_| ())
}

pub(super) fn spawn_waiter(
    mut child: Box<dyn Child + Send + Sync>,
    done: oneshot::Sender<WaitResult>,
) -> io::Result<()> {
    thread::Builder::new()
        .name(WAITER_THREAD_NAME.to_owned())
        .spawn(move || {
            let result = child.wait().map_err(|error| error.to_string());
            let _ = done.send(result);
        })
        .map(|_| ())
}

fn run_writer(mut rx: mpsc::Receiver<Vec<u8>>, mut writer: Box<dyn Write + Send>) {
    #[cfg(windows)]
    let mut normalizer = WindowsTtyInputNormalizer::default();
    while let Some(chunk) = rx.blocking_recv() {
        #[cfg(windows)]
        let chunk = normalizer.normalize(&chunk);
        if writer.write_all(&chunk).is_err() {
            break;
        }
        let _ = writer.flush();
    }
}

fn run_reader(
    mut reader: Box<dyn Read + Send>,
    output: &Mutex<CapturedOutput>,
    queries: &Mutex<TerminalQueryModel>,
    stopped: &AtomicBool,
    max_output_bytes: usize,
) {
    let mut buffer = [0_u8; READ_BUFFER_BYTES];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                if stopped.load(Ordering::Acquire) {
                    continue;
                }
                let chunk = &buffer[..count];
                append_output(output, chunk, max_output_bytes);
                queries
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .process(chunk);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            #[cfg(unix)]
            Err(error) if error.raw_os_error() == Some(nix::errno::Errno::EIO as i32) => break,
            Err(_) => break,
        }
    }
}

pub(super) fn append_output(output: &Mutex<CapturedOutput>, chunk: &[u8], max_output_bytes: usize) {
    let mut guard = output.lock().unwrap_or_else(PoisonError::into_inner);
    let remaining = max_output_bytes.saturating_sub(guard.bytes.len());
    if remaining > 0 {
        guard
            .bytes
            .extend_from_slice(&chunk[..chunk.len().min(remaining)]);
    }
    if chunk.len() > remaining {
        guard.truncated = true;
    }
}

pub(super) fn render_captured(output: &CapturedOutput) -> String {
    let mut rendered = String::from_utf8_lossy(&output.bytes).into_owned();
    if output.truncated {
        rendered.push_str(TRUNCATION_NOTICE);
    }
    rendered
}

pub(super) fn exit_code_from_status(status: &portable_pty::ExitStatus) -> Option<i32> {
    if status.signal().is_some() {
        return None;
    }
    i32::try_from(status.exit_code()).ok()
}

/// Windows ConPTY 输入归一化：换行统一为回车，退格编码为 DEL。
#[cfg(windows)]
#[derive(Default)]
struct WindowsTtyInputNormalizer {
    previous_was_cr: bool,
}

#[cfg(windows)]
impl WindowsTtyInputNormalizer {
    fn normalize(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut normalized = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            match byte {
                b'\x08' => normalized.push(b'\x7f'),
                b'\n' if !self.previous_was_cr => normalized.push(b'\r'),
                b'\n' => {}
                _ => normalized.push(byte),
            }
            self.previous_was_cr = byte == b'\r';
        }
        normalized
    }
}
