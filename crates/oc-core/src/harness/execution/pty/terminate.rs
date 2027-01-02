//! PTY 终止、传输关闭与 Drop 清理：Unix 进程组优先，Windows ConPTY 异步关闭。

use std::sync::PoisonError;
use std::sync::atomic::Ordering;

use portable_pty::ChildKiller;

use super::handle::PtyHandle;
#[cfg(windows)]
use super::io;
use crate::harness::execution::types::ExecutionEnvironmentError;

impl PtyHandle {
    /// 主动终止子进程；对已结束进程保持幂等。
    pub(in crate::harness::execution) fn terminate(
        &mut self,
    ) -> Result<(), ExecutionEnvironmentError> {
        self.terminate_inner()
    }

    pub(super) fn terminate_inner(&mut self) -> Result<(), ExecutionEnvironmentError> {
        self.stopped.store(true, Ordering::Release);
        #[cfg(unix)]
        if let Some(pgid) = self.pgid {
            let killed_group = kill_unix_group(pgid)?;
            self.pgid = None;
            if !killed_group {
                // 子进程可能尚未完成 setsid，进程组还不存在；直接向子进程发 SIGKILL 兜底。
                kill_unix_process(pgid)?;
            }
            self.take_killer();
            return Ok(());
        }
        let Some(mut killer) = self.take_killer() else {
            return Ok(());
        };
        #[cfg(windows)]
        {
            // portable-pty 0.9.0 的 WinChildKiller::kill 返回值不可靠：TerminateProcess
            // 成功时可能返回缓存的 OS 错误，失败时反而返回 Ok。这里按上游语义取反处理，
            // 失败时保留 killer 供 wait/Drop 重试；最终以 child.wait 的退出状态为准。
            if killer.kill().is_ok() {
                self.store_killer(killer);
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            killer
                .kill()
                .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
        }
    }

    fn take_killer(&self) -> Option<Box<dyn ChildKiller + Send + Sync>> {
        self.killer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    #[cfg(windows)]
    fn store_killer(&self, killer: Box<dyn ChildKiller + Send + Sync>) {
        *self.killer.lock().unwrap_or_else(PoisonError::into_inner) = Some(killer);
    }

    fn close_stdin(&mut self) {
        self.writer_tx.take();
    }

    pub(super) fn shutdown_transport(&mut self) {
        self.close_stdin();
        // Windows ConPTY 的输出管道必须等伪控制台关闭才会 EOF/刷新尾部输出；
        // ClosePseudoConsole 可能等待输出排空，放到独立线程避免阻塞 async worker。
        #[cfg(windows)]
        {
            let slave = self.slave.take();
            let master = self
                .master
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if slave.is_some() || master.is_some() {
                let _ = std::thread::Builder::new()
                    .name(io::CLOSE_THREAD_NAME.to_owned())
                    .spawn(move || {
                        drop(slave);
                        drop(master);
                    });
            }
        }
    }

    pub(super) fn disarm(&mut self) {
        self.close_stdin();
        self.take_killer();
        #[cfg(unix)]
        {
            self.pgid = None;
        }
    }
}

impl Drop for PtyHandle {
    fn drop(&mut self) {
        let _ = self.terminate_inner();
        self.shutdown_transport();
    }
}

#[cfg(unix)]
pub(super) fn kill_unix_group(pgid: i32) -> Result<bool, ExecutionEnvironmentError> {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    match killpg(Pid::from_raw(pgid), Signal::SIGKILL) {
        Ok(()) => Ok(true),
        Err(nix::errno::Errno::ESRCH) => Ok(false),
        Err(error) => Err(ExecutionEnvironmentError::Io(error.to_string())),
    }
}

#[cfg(unix)]
fn kill_unix_process(pid: i32) -> Result<(), ExecutionEnvironmentError> {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    match kill(Pid::from_raw(pid), Signal::SIGKILL) {
        Ok(()) | Err(nix::errno::Errno::ESRCH) => Ok(()),
        Err(error) => Err(ExecutionEnvironmentError::Io(error.to_string())),
    }
}
