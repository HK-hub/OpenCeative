//! 本机终端 shell 解析器：校验覆盖路径、推断 shell 风格并委派平台算法。

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::platform_unix;
use super::platform_windows;
use super::port::ShellResolver;
use super::probe::{HostPlatform, ShellProbe, SystemProbe};
use super::types::{
    MAX_TERMINAL_SHELL_PATH_CHARS, ResolvedShell, ShellFlavor, TerminalShell, TerminalShellError,
};

/// 基于本机环境与 PATH 的默认 shell 解析器。
pub struct SystemShellResolver {
    probe: Arc<dyn ShellProbe>,
}

impl SystemShellResolver {
    /// 创建读取当前进程环境的解析器。
    pub fn new() -> Self {
        Self {
            probe: Arc::new(SystemProbe),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_probe(probe: Arc<dyn ShellProbe>) -> Self {
        Self { probe }
    }

    fn resolve_override(
        &self,
        platform: HostPlatform,
        shell: TerminalShell,
        raw_path: &str,
    ) -> Result<ResolvedShell, TerminalShellError> {
        let raw_path = validate_override_path(raw_path)?;
        let selected = if shell.is_default() {
            infer_shell(platform, raw_path)?
        } else {
            shell
        };
        ensure_supported(platform, selected)?;
        let program = self.resolve_override_program(raw_path)?;
        Ok(build_resolved(platform, selected, program))
    }

    fn resolve_override_program(&self, raw_path: &str) -> Result<PathBuf, TerminalShellError> {
        let path = Path::new(raw_path);
        let has_separator = raw_path.contains('/') || raw_path.contains('\\');
        if !has_separator {
            return self
                .probe
                .find_in_path(raw_path)
                .filter(|candidate| self.probe.is_executable(candidate))
                .ok_or_else(|| TerminalShellError::NotFound {
                    shell: raw_path.to_owned(),
                    candidates: raw_path.to_owned(),
                });
        }
        if !is_absolute_for_platform(self.probe.platform(), raw_path) {
            return Err(TerminalShellError::InvalidPath(format!(
                "包含目录的相对路径不允许使用：{raw_path}"
            )));
        }
        if !self.probe.is_executable(path) {
            return Err(TerminalShellError::InvalidPath(format!(
                "文件不存在或不可执行：{raw_path}"
            )));
        }
        Ok(path.to_path_buf())
    }
}

fn is_absolute_for_platform(platform: HostPlatform, raw_path: &str) -> bool {
    if platform == HostPlatform::Windows {
        let bytes = raw_path.as_bytes();
        let has_drive = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/');
        let has_unc = raw_path.starts_with(r"\\") || raw_path.starts_with("//");
        has_drive || has_unc
    } else {
        raw_path.starts_with('/')
    }
}

impl Default for SystemShellResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SystemShellResolver {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SystemShellResolver")
            .field("platform", &self.probe.platform())
            .finish()
    }
}

impl ShellResolver for SystemShellResolver {
    fn resolve(
        &self,
        shell: TerminalShell,
        path_override: Option<&str>,
    ) -> Result<ResolvedShell, TerminalShellError> {
        let platform = self.probe.platform();
        if let Some(path) = path_override.filter(|path| !path.trim().is_empty()) {
            return self.resolve_override(platform, shell, path);
        }
        if platform == HostPlatform::Windows {
            platform_windows::resolve(self.probe.as_ref(), shell)
        } else {
            platform_unix::resolve(self.probe.as_ref(), shell)
        }
    }
}

fn validate_override_path(raw_path: &str) -> Result<&str, TerminalShellError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(TerminalShellError::InvalidPath("路径不能为空".to_owned()));
    }
    if trimmed.chars().count() > MAX_TERMINAL_SHELL_PATH_CHARS {
        return Err(TerminalShellError::InvalidPath(format!(
            "路径长度不能超过 {MAX_TERMINAL_SHELL_PATH_CHARS} 个字符"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(TerminalShellError::InvalidPath(
            "路径不能包含换行或控制字符".to_owned(),
        ));
    }
    Ok(trimmed)
}

fn infer_shell(
    platform: HostPlatform,
    raw_path: &str,
) -> Result<TerminalShell, TerminalShellError> {
    let file_name = raw_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw_path)
        .to_ascii_lowercase();
    let shell = match file_name.as_str() {
        "pwsh" | "pwsh.exe" => TerminalShell::PowerShell7,
        "powershell" | "powershell.exe" => TerminalShell::PowerShell,
        "cmd" | "cmd.exe" => TerminalShell::Cmd,
        "bash" | "bash.exe" | "sh" | "zsh" | "dash" | "fish" => TerminalShell::Bash,
        _ if platform != HostPlatform::Windows => TerminalShell::Bash,
        _ => {
            return Err(TerminalShellError::InvalidPath(format!(
                "无法从路径推断 shell 类型：{raw_path}；请同时配置 tools.command_shell"
            )));
        }
    };
    Ok(shell)
}

fn ensure_supported(
    platform: HostPlatform,
    shell: TerminalShell,
) -> Result<(), TerminalShellError> {
    if platform != HostPlatform::Windows
        && matches!(
            shell,
            TerminalShell::Cmd | TerminalShell::PowerShell7 | TerminalShell::PowerShell
        )
    {
        return Err(TerminalShellError::Unsupported {
            shell: shell.as_str().to_owned(),
            platform: platform.as_str().to_owned(),
        });
    }
    Ok(())
}

fn build_resolved(platform: HostPlatform, shell: TerminalShell, program: PathBuf) -> ResolvedShell {
    match shell {
        TerminalShell::Bash => ResolvedShell::new(
            program,
            ShellFlavor::Posix,
            platform != HostPlatform::Windows,
        ),
        TerminalShell::Cmd => ResolvedShell::new(program, ShellFlavor::Cmd, false),
        TerminalShell::PowerShell7 | TerminalShell::PowerShell => {
            ResolvedShell::new(program, ShellFlavor::PowerShell, false)
        }
        TerminalShell::Default => ResolvedShell::new(program, ShellFlavor::Posix, true),
    }
}
