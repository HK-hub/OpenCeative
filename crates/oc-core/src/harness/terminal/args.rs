//! 按 shell 风格构造一次性命令与交互式终端参数。

use super::types::{ResolvedShell, ShellFlavor};

const POSIX_LOGIN_FLAG: &str = "-l";
const POSIX_COMMAND_FLAG: &str = "-c";
const CMD_DISABLE_AUTORUN_FLAG: &str = "/D";
const CMD_STRIP_QUOTES_FLAG: &str = "/S";
const CMD_COMMAND_FLAG: &str = "/C";
const CMD_QUIET_FLAG: &str = "/Q";
const PWSH_NO_LOGO_FLAG: &str = "-NoLogo";
const PWSH_NO_PROFILE_FLAG: &str = "-NoProfile";
const PWSH_NON_INTERACTIVE_FLAG: &str = "-NonInteractive";
const PWSH_COMMAND_FLAG: &str = "-Command";

impl ResolvedShell {
    /// 构造执行一条命令字符串所需的参数（不含可执行文件本身）。
    pub fn command_args(&self, command: &str) -> Vec<String> {
        match self.flavor() {
            ShellFlavor::Posix => {
                let mut args = Vec::with_capacity(3);
                if self.login_shell() {
                    args.push(POSIX_LOGIN_FLAG.to_owned());
                }
                args.push(POSIX_COMMAND_FLAG.to_owned());
                args.push(command.to_owned());
                args
            }
            ShellFlavor::Cmd => vec![
                CMD_DISABLE_AUTORUN_FLAG.to_owned(),
                CMD_STRIP_QUOTES_FLAG.to_owned(),
                CMD_COMMAND_FLAG.to_owned(),
                command.to_owned(),
            ],
            ShellFlavor::PowerShell => vec![
                PWSH_NO_LOGO_FLAG.to_owned(),
                PWSH_NO_PROFILE_FLAG.to_owned(),
                PWSH_NON_INTERACTIVE_FLAG.to_owned(),
                PWSH_COMMAND_FLAG.to_owned(),
                command.to_owned(),
            ],
        }
    }

    /// 构造交互式终端（无一次性命令）的参数。
    pub fn interactive_args(&self) -> Vec<String> {
        match self.flavor() {
            ShellFlavor::Posix if self.login_shell() => vec![POSIX_LOGIN_FLAG.to_owned()],
            ShellFlavor::Posix => Vec::new(),
            ShellFlavor::Cmd => vec![CMD_QUIET_FLAG.to_owned()],
            ShellFlavor::PowerShell => vec![PWSH_NO_LOGO_FLAG.to_owned()],
        }
    }
}
