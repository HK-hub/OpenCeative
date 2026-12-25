//! 终端 shell 解析端口。

use super::types::{ResolvedShell, TerminalShell, TerminalShellError};

/// 将配置的 shell 类型与可选路径解析为可执行文件及参数风格。
///
/// 实现可以读取本机环境、远程工作区环境或测试替身；调用方只依赖该端口。
pub trait ShellResolver: Send + Sync {
    /// 解析 shell；`path_override` 为空时按平台与 `shell` 自动发现。
    fn resolve(
        &self,
        shell: TerminalShell,
        path_override: Option<&str>,
    ) -> Result<ResolvedShell, TerminalShellError>;
}
