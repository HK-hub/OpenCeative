//! 本机平台能力探测端口与默认实现。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// 当前进程运行平台。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPlatform {
    /// Windows。
    Windows,
    /// macOS。
    MacOs,
    /// Linux。
    Linux,
    /// 其他类 Unix 平台。
    Other,
}

impl HostPlatform {
    /// 探测当前进程平台。
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }

    /// 平台名称（用于诊断与错误信息）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Linux => "linux",
            Self::Other => "unix",
        }
    }
}

pub(crate) trait ShellProbe: Send + Sync {
    fn platform(&self) -> HostPlatform;
    fn var(&self, key: &str) -> Option<OsString>;
    fn find_in_path(&self, executable: &str) -> Option<PathBuf>;
    fn is_executable(&self, path: &Path) -> bool;
}

#[derive(Debug, Default)]
pub(crate) struct SystemProbe;

impl ShellProbe for SystemProbe {
    fn platform(&self) -> HostPlatform {
        HostPlatform::current()
    }

    fn var(&self, key: &str) -> Option<OsString> {
        std::env::var_os(key)
    }

    fn find_in_path(&self, executable: &str) -> Option<PathBuf> {
        which::which(executable).ok()
    }

    fn is_executable(&self, path: &Path) -> bool {
        is_executable_file(path)
    }
}

#[cfg(windows)]
fn is_executable_file(path: &Path) -> bool {
    let regular = std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file());
    let alias =
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink());
    regular || alias
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(any(unix, windows)))]
fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}
