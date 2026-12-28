//! 助手命令行解析：`landlock --write <PATH>... -- <PROGRAM> [ARGS...]`。

/// 助手支持的子命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperMode {
    /// Linux Landlock 文件系统限制。
    Landlock,
}

impl HelperMode {
    /// 解析子命令名。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "landlock" => Some(Self::Landlock),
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
    /// 目标程序。
    pub program: String,
    /// 目标程序参数。
    pub program_args: Vec<String>,
}

/// 助手参数错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HelperArgsError {
    /// 缺少子命令。
    #[error("缺少子命令（当前支持：landlock）")]
    MissingMode,
    /// 子命令不受支持。
    #[error("不支持的助手子命令：{0}")]
    UnknownMode(String),
    /// `--write` 缺少取值。
    #[error("--write 缺少路径")]
    MissingWritePath,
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
        program,
        program_args,
    })
}

fn is_absolute(path: &str) -> bool {
    std::path::Path::new(path).is_absolute()
}
