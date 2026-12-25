//! macOS/Linux 默认 shell 解析：优先 `$SHELL`，回退平台常见路径。

use std::path::PathBuf;

use super::probe::{HostPlatform, ShellProbe};
use super::types::{ResolvedShell, ShellFlavor, TerminalShell, TerminalShellError};

pub(super) fn resolve(
    probe: &dyn ShellProbe,
    shell: TerminalShell,
) -> Result<ResolvedShell, TerminalShellError> {
    match shell {
        TerminalShell::Default => resolve_default(probe),
        TerminalShell::Bash => resolve_bash(probe),
        TerminalShell::Cmd | TerminalShell::PowerShell7 | TerminalShell::PowerShell => {
            Err(TerminalShellError::Unsupported {
                shell: shell.as_str().to_owned(),
                platform: probe.platform().as_str().to_owned(),
            })
        }
    }
}

fn resolve_default(probe: &dyn ShellProbe) -> Result<ResolvedShell, TerminalShellError> {
    if let Some(shell) = probe.var("SHELL") {
        let path = PathBuf::from(shell);
        if !path.as_os_str().is_empty() && probe.is_executable(&path) {
            return Ok(ResolvedShell::new(path, ShellFlavor::Posix, true));
        }
    }
    let candidates = default_candidates(probe.platform());
    first_executable(probe, &candidates)
        .map(|path| ResolvedShell::new(path, ShellFlavor::Posix, true))
        .ok_or_else(|| not_found(TerminalShell::Default, &candidates))
}

fn resolve_bash(probe: &dyn ShellProbe) -> Result<ResolvedShell, TerminalShellError> {
    let mut candidates = probe.find_in_path("bash").into_iter().collect::<Vec<_>>();
    candidates.extend([PathBuf::from("/bin/bash"), PathBuf::from("/usr/bin/bash")]);
    first_executable(probe, &candidates)
        .map(|path| ResolvedShell::new(path, ShellFlavor::Posix, true))
        .ok_or_else(|| not_found(TerminalShell::Bash, &candidates))
}

fn default_candidates(platform: HostPlatform) -> Vec<PathBuf> {
    let paths: &[&str] = match platform {
        HostPlatform::MacOs => &["/bin/zsh", "/bin/bash", "/bin/sh"],
        _ => &["/bin/bash", "/usr/bin/bash", "/bin/sh"],
    };
    paths.iter().map(PathBuf::from).collect()
}

fn first_executable(probe: &dyn ShellProbe, candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|candidate| probe.is_executable(candidate))
        .cloned()
}

fn not_found(shell: TerminalShell, candidates: &[PathBuf]) -> TerminalShellError {
    let candidates = candidates
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(", ");
    TerminalShellError::NotFound {
        shell: shell.as_str().to_owned(),
        candidates,
    }
}
