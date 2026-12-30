//! 固定 argv 的阻塞式 Git 调用器：禁用交互、带截止时间与并发流读取。

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::harness::checkpoint::error::CheckpointError;

pub(super) const GIT_PROGRAM: &str = "git";
const ENV_GIT_DIR: &str = "GIT_DIR";
pub(super) const ENV_INDEX_FILE: &str = "GIT_INDEX_FILE";
pub(super) const ENV_TERMINAL_PROMPT: &str = "GIT_TERMINAL_PROMPT";
pub(super) const ENV_ASKPASS: &str = "GIT_ASKPASS";
const ENV_CONFIG_NOSYSTEM: &str = "GIT_CONFIG_NOSYSTEM";
const ENV_OPTIONAL_LOCKS: &str = "GIT_OPTIONAL_LOCKS";
const ENV_LC_ALL: &str = "LC_ALL";
const LOCALE_C: &str = "C";
pub(super) const DISABLED: &str = "0";
pub(super) const EMPTY: &str = "";
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const MAX_STDERR_SUMMARY_CHARS: usize = 240;

type OutputReader = JoinHandle<Vec<u8>>;

/// Git 命令输出。
pub(super) struct GitOutput {
    pub(super) success: bool,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
}

/// 隔离 Git 目录调用器。
pub(super) struct GitRunner {
    git_dir: PathBuf,
}

impl GitRunner {
    pub(super) fn new(git_dir: PathBuf) -> Self {
        Self { git_dir }
    }

    /// 运行固定 argv 的 Git 命令；失败返回含 stderr 摘要的工作区错误。
    pub(super) fn run(
        &self,
        args: &[String],
        current_dir: Option<&Path>,
        stdin: Option<&[u8]>,
        index_file: Option<&Path>,
        deadline: Instant,
    ) -> Result<GitOutput, CheckpointError> {
        if Instant::now() >= deadline {
            return Err(CheckpointError::Timeout(timeout_ms(deadline)));
        }
        let mut child = self.spawn(args, current_dir, stdin.is_some(), index_file)?;
        let (stdout_handle, stderr_handle) = spawn_readers(&mut child);
        if let Some(input) = stdin {
            write_stdin(&mut child, input)?;
        }
        let success = wait_with_deadline(&mut child, deadline)?;
        Ok(GitOutput {
            success,
            stdout: join_reader(stdout_handle),
            stderr: join_reader(stderr_handle),
        })
    }

    fn spawn(
        &self,
        args: &[String],
        current_dir: Option<&Path>,
        piped_stdin: bool,
        index_file: Option<&Path>,
    ) -> Result<Child, CheckpointError> {
        let mut command = Command::new(GIT_PROGRAM);
        command
            .args(args)
            .env(ENV_GIT_DIR, &self.git_dir)
            .env(ENV_TERMINAL_PROMPT, DISABLED)
            .env(ENV_ASKPASS, EMPTY)
            .env(ENV_CONFIG_NOSYSTEM, DISABLED)
            .env(ENV_OPTIONAL_LOCKS, DISABLED)
            .env(ENV_LC_ALL, LOCALE_C)
            .stdin(if piped_stdin {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = current_dir {
            command.current_dir(dir);
        }
        if let Some(index_file) = index_file {
            command.env(index_env_key(), index_file);
        }
        command
            .spawn()
            .map_err(|error| CheckpointError::Workspace(format!("无法启动 git：{error}")))
    }

    /// 运行 Git 命令并要求成功，返回 stdout 原始字节。
    pub(super) fn run_ok(
        &self,
        args: &[String],
        current_dir: Option<&std::path::Path>,
        stdin: Option<&[u8]>,
        index_file: Option<&std::path::Path>,
        deadline: Instant,
    ) -> Result<Vec<u8>, CheckpointError> {
        let output = self.run(args, current_dir, stdin, index_file, deadline)?;
        if !output.success {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let summary: String = stderr
                .trim()
                .chars()
                .take(MAX_STDERR_SUMMARY_CHARS)
                .collect();
            return Err(CheckpointError::Workspace(format!(
                "git 命令失败：{summary}"
            )));
        }
        Ok(output.stdout)
    }

    /// 运行 Git 命令并要求成功，返回修剪后的 UTF-8 文本。
    pub(super) fn run_text(
        &self,
        args: &[String],
        current_dir: Option<&std::path::Path>,
        stdin: Option<&[u8]>,
        index_file: Option<&std::path::Path>,
        deadline: Instant,
    ) -> Result<String, CheckpointError> {
        let bytes = self.run_ok(args, current_dir, stdin, index_file, deadline)?;
        String::from_utf8(bytes)
            .map(|text| text.trim().to_owned())
            .map_err(|_| CheckpointError::Workspace("git 输出不是有效 UTF-8".to_owned()))
    }
}

fn spawn_readers(child: &mut Child) -> (Option<OutputReader>, Option<OutputReader>) {
    (
        child.stdout.take().map(read_in_background),
        child.stderr.take().map(read_in_background),
    )
}

fn read_in_background(mut stream: impl Read + Send + 'static) -> OutputReader {
    thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = stream.read_to_end(&mut buffer);
        buffer
    })
}

fn join_reader(handle: Option<OutputReader>) -> Vec<u8> {
    handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default()
}

fn write_stdin(child: &mut Child, input: &[u8]) -> Result<(), CheckpointError> {
    let Some(mut sink) = child.stdin.take() else {
        return Ok(());
    };
    if let Err(error) = sink.write_all(input) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(CheckpointError::Workspace(format!(
            "写入 git 标准输入失败：{error}"
        )));
    }
    Ok(())
}

fn wait_with_deadline(
    child: &mut std::process::Child,
    deadline: Instant,
) -> Result<bool, CheckpointError> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CheckpointError::Timeout(timeout_ms(deadline)));
                }
                thread::sleep(POLL_INTERVAL.min(deadline.saturating_duration_since(now)));
            }
            Err(error) => {
                return Err(CheckpointError::Workspace(format!(
                    "等待 git 进程失败：{error}"
                )));
            }
        }
    }
}

fn timeout_ms(deadline: Instant) -> u64 {
    let now = Instant::now();
    let remaining = deadline.saturating_duration_since(now);
    u64::try_from(remaining.as_millis()).unwrap_or(u64::MAX)
}

/// 将环境变量键暴露给调用方（避免在别处重复字面量）。
pub(super) fn index_env_key() -> &'static str {
    ENV_INDEX_FILE
}
