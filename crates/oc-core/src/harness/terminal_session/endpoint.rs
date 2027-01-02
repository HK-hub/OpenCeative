//! 终端守护进程本地端点解析与可执行文件发现。

#[cfg(windows)]
use std::collections::hash_map::DefaultHasher;
#[cfg(windows)]
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

#[cfg(windows)]
const DAEMON_BINARY_NAME: &str = "oc-pty-daemon.exe";
#[cfg(not(windows))]
const DAEMON_BINARY_NAME: &str = "oc-pty-daemon";

/// 计算默认守护进程端点：Unix 为应用数据目录下的 socket，Windows 为按目录哈希隔离的命名管道。
pub fn default_daemon_endpoint(app_data_dir: &Path) -> String {
    #[cfg(unix)]
    {
        app_data_dir
            .join("pty-daemon.sock")
            .to_string_lossy()
            .into_owned()
    }
    #[cfg(windows)]
    {
        let mut hasher = DefaultHasher::new();
        app_data_dir.hash(&mut hasher);
        format!(r"\\.\pipe\opencreative-pty-{:x}", hasher.finish())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = app_data_dir;
        String::new()
    }
}

/// 尝试启动同目录的终端守护进程可执行文件；成功发起进程返回 true。
pub fn spawn_daemon_process(endpoint: &str) -> bool {
    let Some(binary) = daemon_binary() else {
        return false;
    };
    let mut command = std::process::Command::new(binary);
    command
        .arg("--endpoint")
        .arg(endpoint)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn().is_ok()
}

fn daemon_binary() -> Option<PathBuf> {
    let current = std::env::current_exe().ok()?;
    let directory = current.parent()?;
    let candidate = directory.join(DAEMON_BINARY_NAME);
    candidate.is_file().then_some(candidate)
}
