//! Windows shell 自动发现：按 shell 类型探测常见安装位置与 PATH。

use std::path::{Path, PathBuf};

use super::probe::ShellProbe;
use super::types::{ResolvedShell, ShellFlavor, TerminalShell, TerminalShellError};

const PWSH_EXE: &str = "pwsh.exe";
const POWERSHELL_EXE: &str = "powershell.exe";
const CMD_EXE: &str = "cmd.exe";
const BASH_EXE: &str = "bash.exe";
const DEFAULT_CANDIDATES: &str = "pwsh.exe, powershell.exe, cmd.exe";

pub(super) fn resolve(
    probe: &dyn ShellProbe,
    shell: TerminalShell,
) -> Result<ResolvedShell, TerminalShellError> {
    match shell {
        TerminalShell::Default => resolve_default(probe),
        TerminalShell::Bash => find_bash(probe)
            .map(|path| resolved(path, ShellFlavor::Posix))
            .ok_or_else(|| not_found(shell, bash_candidates(probe))),
        TerminalShell::Cmd => find_cmd(probe)
            .map(|path| resolved(path, ShellFlavor::Cmd))
            .ok_or_else(|| not_found(shell, cmd_candidates(probe))),
        TerminalShell::PowerShell7 => find_powershell7(probe)
            .map(|path| resolved(path, ShellFlavor::PowerShell))
            .ok_or_else(|| not_found(shell, powershell7_candidates(probe))),
        TerminalShell::PowerShell => find_powershell(probe)
            .map(|path| resolved(path, ShellFlavor::PowerShell))
            .ok_or_else(|| not_found(shell, powershell_candidates(probe))),
    }
}

fn resolve_default(probe: &dyn ShellProbe) -> Result<ResolvedShell, TerminalShellError> {
    find_powershell7(probe)
        .or_else(|| find_powershell(probe))
        .or_else(|| find_cmd(probe))
        .map(|path| {
            let flavor = if path
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(CMD_EXE)
            {
                ShellFlavor::Cmd
            } else {
                ShellFlavor::PowerShell
            };
            resolved(path, flavor)
        })
        .ok_or_else(|| not_found(TerminalShell::Default, vec![DEFAULT_CANDIDATES.to_owned()]))
}

fn resolved(program: PathBuf, flavor: ShellFlavor) -> ResolvedShell {
    ResolvedShell::new(program, flavor, false)
}

fn find_powershell7(probe: &dyn ShellProbe) -> Option<PathBuf> {
    first_executable(probe, powershell7_paths(probe))
}

fn find_powershell(probe: &dyn ShellProbe) -> Option<PathBuf> {
    first_executable(probe, powershell_paths(probe))
}

fn find_cmd(probe: &dyn ShellProbe) -> Option<PathBuf> {
    first_executable(probe, cmd_paths(probe))
}

fn find_bash(probe: &dyn ShellProbe) -> Option<PathBuf> {
    first_executable(probe, bash_paths(probe))
}

fn first_executable(
    probe: &dyn ShellProbe,
    candidates: impl IntoIterator<Item = PathBuf>,
) -> Option<PathBuf> {
    candidates
        .into_iter()
        .find(|candidate| probe.is_executable(candidate))
}

fn powershell7_paths(probe: &dyn ShellProbe) -> Vec<PathBuf> {
    let mut paths = path_lookup(probe, "pwsh");
    paths.push(windows_join(
        &program_files(probe),
        &["PowerShell", "7", PWSH_EXE],
    ));
    if let Some(x86) = env_path(probe, "ProgramFiles(x86)") {
        paths.push(windows_join(&x86, &["PowerShell", "7", PWSH_EXE]));
    }
    if let Some(local) = env_path(probe, "LOCALAPPDATA") {
        paths.push(windows_join(
            &local,
            &["Microsoft", "WindowsApps", PWSH_EXE],
        ));
    }
    paths
}

fn powershell_paths(probe: &dyn ShellProbe) -> Vec<PathBuf> {
    let mut paths = vec![windows_join(
        &system_root(probe),
        &["System32", "WindowsPowerShell", "v1.0", POWERSHELL_EXE],
    )];
    paths.extend(path_lookup(probe, "powershell"));
    paths
}

fn cmd_paths(probe: &dyn ShellProbe) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(comspec) = env_path(probe, "ComSpec") {
        paths.push(comspec);
    }
    paths.push(windows_join(&system_root(probe), &["System32", CMD_EXE]));
    paths.extend(path_lookup(probe, "cmd"));
    paths
}

fn bash_paths(probe: &dyn ShellProbe) -> Vec<PathBuf> {
    let program_files = program_files(probe);
    let mut paths = vec![
        windows_join(&program_files, &["Git", "bin", BASH_EXE]),
        windows_join(&program_files, &["Git", "usr", "bin", BASH_EXE]),
    ];
    if let Some(x86) = env_path(probe, "ProgramFiles(x86)") {
        paths.push(windows_join(&x86, &["Git", "bin", BASH_EXE]));
    }
    if let Some(local) = env_path(probe, "LOCALAPPDATA") {
        paths.push(windows_join(&local, &["Programs", "Git", "bin", BASH_EXE]));
    }
    paths.extend(path_lookup(probe, "bash"));
    paths.extend(path_lookup(probe, BASH_EXE));
    paths
}

fn powershell7_candidates(probe: &dyn ShellProbe) -> Vec<String> {
    render_candidates(powershell7_paths(probe))
}

fn powershell_candidates(probe: &dyn ShellProbe) -> Vec<String> {
    render_candidates(powershell_paths(probe))
}

fn cmd_candidates(probe: &dyn ShellProbe) -> Vec<String> {
    render_candidates(cmd_paths(probe))
}

fn bash_candidates(probe: &dyn ShellProbe) -> Vec<String> {
    render_candidates(bash_paths(probe))
}

fn path_lookup(probe: &dyn ShellProbe, executable: &str) -> Vec<PathBuf> {
    probe.find_in_path(executable).into_iter().collect()
}

fn render_candidates(paths: Vec<PathBuf>) -> Vec<String> {
    let mut rendered: Vec<String> = paths
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    rendered.sort();
    rendered.dedup();
    rendered
}

fn env_path(probe: &dyn ShellProbe, key: &str) -> Option<PathBuf> {
    probe
        .var(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn program_files(probe: &dyn ShellProbe) -> PathBuf {
    env_path(probe, "ProgramW6432")
        .or_else(|| env_path(probe, "ProgramFiles"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
}

fn system_root(probe: &dyn ShellProbe) -> PathBuf {
    env_path(probe, "SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

fn windows_join(base: &Path, parts: &[&str]) -> PathBuf {
    let mut text = base
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_owned();
    for part in parts {
        text.push('\\');
        text.push_str(part);
    }
    PathBuf::from(text)
}

fn not_found(shell: TerminalShell, candidates: Vec<String>) -> TerminalShellError {
    TerminalShellError::NotFound {
        shell: shell.as_str().to_owned(),
        candidates: candidates.join(", "),
    }
}
