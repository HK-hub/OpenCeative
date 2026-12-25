//! 终端 shell 配置值、解析结果与错误类型。

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 配置值：由平台自动选择默认 shell。
pub const SHELL_VALUE_DEFAULT: &str = "default";
/// 配置值：Bash（Windows 上通常为 Git Bash，Unix 上为 bash）。
pub const SHELL_VALUE_BASH: &str = "bash";
/// 配置值：Windows 命令提示符。
pub const SHELL_VALUE_CMD: &str = "cmd";
/// 配置值：PowerShell 7（`pwsh`）。
pub const SHELL_VALUE_POWERSHELL7: &str = "powershell7";
/// 配置值：Windows PowerShell 5.x（`powershell.exe`）。
pub const SHELL_VALUE_POWERSHELL: &str = "powershell";
/// 终端 shell 路径配置的最大字符数。
pub const MAX_TERMINAL_SHELL_PATH_CHARS: usize = 1_024;

/// 终端 shell 选择（对应数据库配置 `tools.command_shell`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalShell {
    /// 自动选择平台默认 shell。
    #[default]
    Default,
    /// Bash。
    Bash,
    /// Windows `cmd.exe`。
    Cmd,
    /// PowerShell 7 (`pwsh`)。
    PowerShell7,
    /// Windows PowerShell (`powershell.exe`)。
    PowerShell,
}

impl TerminalShell {
    /// 返回配置值字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => SHELL_VALUE_DEFAULT,
            Self::Bash => SHELL_VALUE_BASH,
            Self::Cmd => SHELL_VALUE_CMD,
            Self::PowerShell7 => SHELL_VALUE_POWERSHELL7,
            Self::PowerShell => SHELL_VALUE_POWERSHELL,
        }
    }

    /// 解析配置值字符串；非法值返回 `None`。
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            SHELL_VALUE_DEFAULT => Some(Self::Default),
            SHELL_VALUE_BASH => Some(Self::Bash),
            SHELL_VALUE_CMD => Some(Self::Cmd),
            SHELL_VALUE_POWERSHELL7 => Some(Self::PowerShell7),
            SHELL_VALUE_POWERSHELL => Some(Self::PowerShell),
            _ => None,
        }
    }

    /// 是否表示自动选择。
    pub fn is_default(self) -> bool {
        self == Self::Default
    }
}

impl fmt::Display for TerminalShell {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// 解析后的 shell 参数风格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellFlavor {
    /// POSIX 风格（bash/zsh/sh/dash/fish 等）：`-c` 执行命令。
    Posix,
    /// Windows cmd：`/C` 执行命令。
    Cmd,
    /// PowerShell：`-Command` 执行命令。
    PowerShell,
}

/// 已解析的终端 shell：可执行文件 + 参数风格 + 是否登录 shell。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedShell {
    program: PathBuf,
    flavor: ShellFlavor,
    login_shell: bool,
}

impl ResolvedShell {
    /// 构造解析结果。
    pub fn new(program: PathBuf, flavor: ShellFlavor, login_shell: bool) -> Self {
        Self {
            program,
            flavor,
            login_shell,
        }
    }

    /// 可执行文件路径。
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// 参数风格。
    pub fn flavor(&self) -> ShellFlavor {
        self.flavor
    }

    /// 是否以登录 shell 方式启动（Unix 默认 shell 用于加载用户配置与 PATH）。
    pub fn login_shell(&self) -> bool {
        self.login_shell
    }
}

/// 终端 shell 解析错误。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TerminalShellError {
    /// 当前平台不支持所选 shell。
    #[error("终端 shell `{shell}` 在当前平台（{platform}）不受支持")]
    Unsupported {
        /// 选择的 shell。
        shell: String,
        /// 当前平台名称。
        platform: String,
    },
    /// 没有找到可执行文件。
    #[error("找不到可用的终端 shell `{shell}`（已检查：{candidates}）")]
    NotFound {
        /// 选择的 shell。
        shell: String,
        /// 候选路径列表。
        candidates: String,
    },
    /// 路径配置无效。
    #[error("终端 shell 路径无效：{0}")]
    InvalidPath(String),
}
