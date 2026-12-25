//! PTY 阻塞读写桥接、有界输出捕获、退出码映射与 Windows 输入归一化。

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc;

use super::query::TerminalQueryResponder;

pub(super) const WRITER_QUEUE_CAPACITY: usize = 128;
const READ_BUFFER_BYTES: usize = 8 * 1024;
const TRUNCATION_NOTICE: &str = "\n[PTY 输出已截断：超过配置上限的字节已丢弃]\n";

#[derive(Debug, Default)]
pub(super) struct CapturedOutput {
    bytes: Vec<u8>,
    truncated: bool,
}

pub(super) fn run_writer(mut rx: mpsc::Receiver<Vec<u8>>, mut writer: Box<dyn Write + Send>) {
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

pub(super) fn run_reader(
    mut reader: Box<dyn Read + Send>,
    output: Arc<Mutex<CapturedOutput>>,
    replies: mpsc::Sender<Vec<u8>>,
    max_output_bytes: usize,
) {
    let mut buffer = [0_u8; READ_BUFFER_BYTES];
    let mut responder = TerminalQueryResponder::default();
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                let chunk = &buffer[..count];
                append_output(&output, chunk, max_output_bytes);
                let reply = responder.feed(chunk);
                if !reply.is_empty() && replies.blocking_send(reply).is_err() {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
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
