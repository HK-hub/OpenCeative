//! 持久终端 IO 线程与跨平台进程终止：阻塞读写放在命名 OS 线程。

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use portable_pty::{Child, ChildKiller, ExitStatus, PtySize};
use tokio::sync::mpsc;

use crate::harness::clock::Clock;
use crate::harness::execution::{TerminalQueryModel, TerminalSize};

use super::super::ring::OutputRing;
use super::super::types::TerminalSessionStatus;
use super::session::SessionStatusState;

const READER_THREAD_NAME: &str = "oc-term-reader";
const WRITER_THREAD_NAME: &str = "oc-term-writer";
const WAITER_THREAD_NAME: &str = "oc-term-wait";
const READ_BUFFER_BYTES: usize = 8 * 1024;

pub(super) fn to_pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

pub(super) fn spawn_writer(mut rx: mpsc::Receiver<Vec<u8>>, mut writer: Box<dyn Write + Send>) {
    let _ = std::thread::Builder::new()
        .name(WRITER_THREAD_NAME.to_owned())
        .spawn(move || {
            while let Some(chunk) = rx.blocking_recv() {
                if writer.write_all(&chunk).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
        });
}

pub(super) fn spawn_reader(
    mut reader: Box<dyn Read + Send>,
    ring: Arc<Mutex<OutputRing>>,
    queries: Arc<Mutex<TerminalQueryModel>>,
    stopped: Arc<AtomicBool>,
) {
    let _ = std::thread::Builder::new()
        .name(READER_THREAD_NAME.to_owned())
        .spawn(move || {
            let mut buffer = [0_u8; READ_BUFFER_BYTES];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if stopped.load(Ordering::Acquire) {
                            continue;
                        }
                        let chunk = &buffer[..count];
                        ring.lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(chunk);
                        queries
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .process(chunk);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });
}

pub(super) fn spawn_waiter(
    mut child: Box<dyn Child + Send + Sync>,
    status: Arc<Mutex<SessionStatusState>>,
    clock: Arc<dyn Clock>,
) {
    let _ = std::thread::Builder::new()
        .name(WAITER_THREAD_NAME.to_owned())
        .spawn(move || {
            let exit = child.wait().ok();
            let mut guard = status.lock().unwrap_or_else(PoisonError::into_inner);
            guard.exit_code = exit.as_ref().and_then(exit_code);
            if guard.status == TerminalSessionStatus::Running {
                guard.status = TerminalSessionStatus::Exited;
            }
            guard.updated_at_ms = clock.now_ms();
        });
}

fn exit_code(status: &ExitStatus) -> Option<i32> {
    if status.signal().is_some() {
        return None;
    }
    Some(status.exit_code() as i32)
}

pub(super) fn kill_process(
    killer: &Mutex<Option<Box<dyn ChildKiller + Send + Sync>>>,
    #[cfg(unix)] pgid: Option<i32>,
) {
    #[cfg(unix)]
    if let Some(pgid) = pgid {
        use nix::sys::signal::{Signal, killpg};
        use nix::unistd::Pid;
        let _ = killpg(Pid::from_raw(pgid), Signal::SIGKILL);
        let _ = killer.lock().unwrap_or_else(PoisonError::into_inner).take();
        return;
    }
    if let Some(mut handle) = killer.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let _ = handle.kill();
    }
}
