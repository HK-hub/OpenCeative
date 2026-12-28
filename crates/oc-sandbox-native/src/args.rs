//! 助手命令行解析：`<MODE> [--write <PATH>]... [--network deny|allow] -- <PROGRAM> [ARGS...]`。

/// 助手支持的子命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperMode {
    /// Linux 内核原语：Landlock 文件系统限制 + seccomp syscall 过滤。
    Linux,
    /// Windows Job Object：进程树随助手退出而收敛。
    WindowsJob,
    /// Windows AppContainer：低权限容器 + 目录授权。
    WindowsAppContainer,
}

impl HelperMode {
    /// 解析子命令名。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "linux" => Some(Self::Linux),
            "windows-job" => Some(Self::WindowsJob),
            "windows-appcontainer" => Some(Self::WindowsAppContainer),
            _ => None,
        }
    }
}

/// 网络档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelperNetwork {
    /// 通过 seccomp 阻断网络 syscall（默认）。
    #[default]
    Deny,
    /// 不阻断网络 syscall。
    Allow,
}

impl HelperNetwork {
    /// 解析网络档位。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "deny" => Some(Self::Deny),
            "allow" => Some(Self::Allow),
            _ => None,
        }
    }
}

/// 解析后的助手请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperRequest {
    /// 沙箱模式。
    pub mode: HelperMode,
    /// 允许写入的路径（绝对路径）。
    pub write_paths: Vec<String>,
    /// 允许访问的路径（AppContainer ACL 授权）。
    pub allow_paths: Vec<String>,
    /// 网络档位。
    pub network: HelperNetwork,
    /// 目标程序。
    pub program: String,
    /// 目标程序参数。
    pub program_args: Vec<String>,
}

/// 助手参数错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HelperArgsError {
    /// 缺少子命令。
    #[error("缺少子命令（当前支持：linux）")]
    MissingMode,
    /// 子命令不受支持。
    #[error("不支持的助手子命令：{0}")]
    UnknownMode(String),
    /// `--write` 缺少取值。
    #[error("--write 缺少路径")]
    MissingWritePath,
    /// `--network` 缺少取值或取值非法。
    #[error("--network 只接受 deny 或 allow")]
    InvalidNetwork,
    /// `--allow` 缺少取值或取值非法。
    #[error("--allow 只接受绝对路径：{0}")]
    InvalidAllowPath(String),
    /// 缺少 `--` 分隔符。
    #[error("缺少 `--` 分隔符与目标程序")]
    MissingSeparator,
    /// 未给出目标程序。
    #[error("缺少目标程序")]
    MissingProgram,
    /// 写路径不是绝对路径。
    #[error("写路径必须是绝对路径：{0}")]
    RelativeWritePath(String),
}

/// 解析助手参数（不含程序自身的 argv 第 0 项）。
pub fn parse<I, S>(args: I) -> Result<HelperRequest, HelperArgsError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut iter = args.into_iter().map(Into::into);
    let mode_raw = iter.next().ok_or(HelperArgsError::MissingMode)?;
    let mode = HelperMode::parse(&mode_raw).ok_or(HelperArgsError::UnknownMode(mode_raw))?;
    let mut write_paths = Vec::new();
    let mut allow_paths = Vec::new();
    let mut network = HelperNetwork::default();
    let mut program = None;
    let mut program_args = Vec::new();
    while let Some(arg) = iter.next() {
        if program.is_some() {
            program_args.push(arg);
            continue;
        }
        match arg.as_str() {
            "--write" => {
                let path = iter.next().ok_or(HelperArgsError::MissingWritePath)?;
                if !is_absolute(&path) {
                    return Err(HelperArgsError::RelativeWritePath(path));
                }
                write_paths.push(path);
            }
            "--network" => {
                let value = iter.next().ok_or(HelperArgsError::InvalidNetwork)?;
                network = HelperNetwork::parse(&value).ok_or(HelperArgsError::InvalidNetwork)?;
            }
            "--allow" => {
                let path = iter
                    .next()
                    .ok_or_else(|| HelperArgsError::InvalidAllowPath("缺少路径".to_owned()))?;
                if !is_absolute(&path) {
                    return Err(HelperArgsError::InvalidAllowPath(path));
                }
                allow_paths.push(path);
            }
            "--" => {
                program = Some(iter.next().ok_or(HelperArgsError::MissingProgram)?);
            }
            other => {
                return Err(HelperArgsError::UnknownMode(other.to_owned()));
            }
        }
    }
    let program = program.ok_or(HelperArgsError::MissingSeparator)?;
    Ok(HelperRequest {
        mode,
        write_paths,
        allow_paths,
        network,
        program,
        program_args,
    })
}

fn is_absolute(path: &str) -> bool {
    std::path::Path::new(path).is_absolute()
}

#[cfg(test)]
mod internal {
    //! 仅覆盖本文件内极小私有纯函数（默认值语义）。

    use super::*;

    #[test]
    fn network_defaults_to_deny() {
        assert_eq!(HelperNetwork::default(), HelperNetwork::Deny);
    }
}
