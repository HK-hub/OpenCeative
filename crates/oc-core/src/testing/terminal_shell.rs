//! 终端 shell 解析的跨平台算法测试（通过可注入探测替身覆盖 Windows/macOS/Linux）。

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::harness::terminal::{
    HostPlatform, ShellFlavor, ShellProbe, ShellResolver, SystemShellResolver, TerminalShell,
    TerminalShellError,
};

struct FakeProbe {
    platform: HostPlatform,
    vars: HashMap<String, OsString>,
    path_bins: HashMap<String, PathBuf>,
    executable_files: HashSet<PathBuf>,
}

impl Default for FakeProbe {
    fn default() -> Self {
        Self {
            platform: HostPlatform::Other,
            vars: HashMap::new(),
            path_bins: HashMap::new(),
            executable_files: HashSet::new(),
        }
    }
}

impl FakeProbe {
    fn platform(platform: HostPlatform) -> Self {
        Self {
            platform,
            ..Self::default()
        }
    }

    fn with_var(mut self, key: &str, value: &str) -> Self {
        self.vars.insert(key.to_owned(), OsString::from(value));
        self
    }

    fn with_path_bin(mut self, name: &str, path: &str) -> Self {
        let path = PathBuf::from(path);
        self.path_bins.insert(name.to_owned(), path.clone());
        self.executable_files.insert(path);
        self
    }

    fn with_executable(mut self, path: &str) -> Self {
        self.executable_files.insert(PathBuf::from(path));
        self
    }
}

impl ShellProbe for FakeProbe {
    fn platform(&self) -> HostPlatform {
        self.platform
    }

    fn var(&self, key: &str) -> Option<OsString> {
        self.vars.get(key).cloned()
    }

    fn find_in_path(&self, executable: &str) -> Option<PathBuf> {
        self.path_bins.get(executable).cloned()
    }

    fn is_executable(&self, path: &Path) -> bool {
        self.executable_files.contains(path)
    }
}

fn resolver(probe: FakeProbe) -> SystemShellResolver {
    SystemShellResolver::with_probe(Arc::new(probe))
}

fn windows_probe() -> FakeProbe {
    FakeProbe::platform(HostPlatform::Windows)
        .with_var("ProgramFiles", r"C:\Program Files")
        .with_var("SystemRoot", r"C:\Windows")
        .with_var("ComSpec", r"C:\Windows\System32\cmd.exe")
}

#[test]
fn windows_default_prefers_pwsh_then_powershell_then_cmd() {
    let full = resolver(
        windows_probe()
            .with_executable(r"C:\Program Files\PowerShell\7\pwsh.exe")
            .with_executable(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
            .with_executable(r"C:\Windows\System32\cmd.exe"),
    );
    let resolved = full
        .resolve(TerminalShell::Default, None)
        .expect("默认 shell");
    assert_eq!(
        resolved.program(),
        Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe")
    );
    assert_eq!(resolved.flavor(), ShellFlavor::PowerShell);

    let legacy = resolver(
        windows_probe()
            .with_executable(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
            .with_executable(r"C:\Windows\System32\cmd.exe"),
    );
    let resolved = legacy
        .resolve(TerminalShell::Default, None)
        .expect("回退 Windows PowerShell");
    assert_eq!(resolved.flavor(), ShellFlavor::PowerShell);

    let cmd = resolver(windows_probe().with_executable(r"C:\Windows\System32\cmd.exe"));
    let resolved = cmd.resolve(TerminalShell::Default, None).expect("回退 cmd");
    assert_eq!(
        resolved.program(),
        Path::new(r"C:\Windows\System32\cmd.exe")
    );
    assert_eq!(resolved.flavor(), ShellFlavor::Cmd);
}

#[test]
fn windows_presets_resolve_expected_flavors_and_do_not_downgrade() {
    let probe = windows_probe()
        .with_executable(r"C:\Program Files\PowerShell\7\pwsh.exe")
        .with_executable(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
        .with_executable(r"C:\Windows\System32\cmd.exe")
        .with_executable(r"C:\Program Files\Git\bin\bash.exe");
    let host_resolver = resolver(probe);
    assert_eq!(
        host_resolver
            .resolve(TerminalShell::Bash, None)
            .expect("bash")
            .flavor(),
        ShellFlavor::Posix
    );
    assert_eq!(
        host_resolver
            .resolve(TerminalShell::Cmd, None)
            .expect("cmd")
            .flavor(),
        ShellFlavor::Cmd
    );
    assert_eq!(
        host_resolver
            .resolve(TerminalShell::PowerShell7, None)
            .expect("pwsh")
            .flavor(),
        ShellFlavor::PowerShell
    );
    assert_eq!(
        host_resolver
            .resolve(TerminalShell::PowerShell, None)
            .expect("powershell")
            .flavor(),
        ShellFlavor::PowerShell
    );

    let legacy_only = resolver(
        windows_probe()
            .with_executable(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
            .with_executable(r"C:\Windows\System32\cmd.exe"),
    );
    let error = legacy_only
        .resolve(TerminalShell::PowerShell7, None)
        .expect_err("显式选择 PowerShell 7 不应静默降级");
    assert!(matches!(error, TerminalShellError::NotFound { .. }));
}

#[test]
fn unix_default_uses_shell_env_and_platform_fallback() {
    let env_shell = resolver(
        FakeProbe::platform(HostPlatform::Linux)
            .with_var("SHELL", "/usr/bin/fish")
            .with_executable("/usr/bin/fish"),
    );
    let resolved = env_shell
        .resolve(TerminalShell::Default, None)
        .expect("SHELL 优先");
    assert_eq!(resolved.program(), Path::new("/usr/bin/fish"));
    assert_eq!(resolved.flavor(), ShellFlavor::Posix);
    assert!(resolved.login_shell());
    assert_eq!(
        resolved.command_args("echo ok"),
        vec!["-l", "-c", "echo ok"]
    );

    let linux = resolver(
        FakeProbe::platform(HostPlatform::Linux)
            .with_executable("/bin/bash")
            .with_executable("/bin/sh"),
    );
    assert_eq!(
        linux
            .resolve(TerminalShell::Default, None)
            .expect("Linux 回退 bash")
            .program(),
        Path::new("/bin/bash")
    );

    let macos = resolver(
        FakeProbe::platform(HostPlatform::MacOs)
            .with_executable("/bin/zsh")
            .with_executable("/bin/bash"),
    );
    assert_eq!(
        macos
            .resolve(TerminalShell::Default, None)
            .expect("macOS 回退 zsh")
            .program(),
        Path::new("/bin/zsh")
    );

    let unsupported = macos
        .resolve(TerminalShell::Cmd, None)
        .expect_err("Unix 不支持 cmd");
    assert!(matches!(
        unsupported,
        TerminalShellError::Unsupported { .. }
    ));
}

#[test]
fn explicit_override_path_wins_and_infers_flavor() {
    let windows = resolver(
        windows_probe()
            .with_path_bin("pwsh", r"C:\Other\pwsh.exe")
            .with_executable(r"C:\Tools\pwsh.exe")
            .with_executable(r"C:\Tools\myshell.exe"),
    );
    let resolved = windows
        .resolve(TerminalShell::Default, Some(r"C:\Tools\pwsh.exe"))
        .expect("覆盖路径优先");
    assert_eq!(resolved.program(), Path::new(r"C:\Tools\pwsh.exe"));
    assert_eq!(resolved.flavor(), ShellFlavor::PowerShell);

    let unknown = windows
        .resolve(TerminalShell::Default, Some(r"C:\Tools\myshell.exe"))
        .expect_err("未知可执行文件需显式 shell 类型");
    assert!(matches!(unknown, TerminalShellError::InvalidPath(_)));

    let relative = windows
        .resolve(TerminalShell::PowerShell7, Some(r"tools\pwsh.exe"))
        .expect_err("带目录相对路径应拒绝");
    assert!(matches!(relative, TerminalShellError::InvalidPath(_)));

    let unix =
        resolver(FakeProbe::platform(HostPlatform::Linux).with_executable("/opt/custom/shell"));
    let resolved = unix
        .resolve(TerminalShell::Default, Some("/opt/custom/shell"))
        .expect("Unix 自定义路径");
    assert_eq!(resolved.program(), Path::new("/opt/custom/shell"));
    assert_eq!(resolved.flavor(), ShellFlavor::Posix);
    assert!(resolved.login_shell());
}

#[test]
fn shell_arguments_follow_selected_flavor() {
    let windows = resolver(
        windows_probe()
            .with_executable(r"C:\Program Files\PowerShell\7\pwsh.exe")
            .with_executable(r"C:\Windows\System32\cmd.exe"),
    );
    let pwsh = windows
        .resolve(TerminalShell::PowerShell7, None)
        .expect("pwsh");
    assert_eq!(
        pwsh.command_args("Get-Date"),
        vec![
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Date"
        ]
    );
    assert_eq!(pwsh.interactive_args(), vec!["-NoLogo"]);

    let cmd = windows.resolve(TerminalShell::Cmd, None).expect("cmd");
    assert_eq!(
        cmd.command_args("echo ok"),
        vec!["/D", "/S", "/C", "echo ok"]
    );
    assert_eq!(cmd.interactive_args(), vec!["/Q"]);
}

#[test]
fn terminal_shell_parse_round_trips_allowed_values() {
    for shell in [
        TerminalShell::Default,
        TerminalShell::Bash,
        TerminalShell::Cmd,
        TerminalShell::PowerShell7,
        TerminalShell::PowerShell,
    ] {
        assert_eq!(TerminalShell::parse(shell.as_str()), Some(shell));
    }
    assert_eq!(TerminalShell::parse("fish"), None);
}
