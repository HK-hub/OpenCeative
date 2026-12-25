//! 终端 shell 选择与解析：把配置中心的 shell 类型/路径解析为可执行文件与参数。
//!
//! 该模块不直接启动进程；解析结果交给 `ExecutionEnvironment`，因此 Native 与
//! Sandboxed 后端可以共享同一套 shell 选择语义，而不会把平台探测泄漏到工具层。

mod args;
mod platform_unix;
mod platform_windows;
mod port;
mod probe;
mod system;
mod types;

pub use port::ShellResolver;
pub use probe::HostPlatform;
#[cfg(test)]
pub(crate) use probe::ShellProbe;
pub use system::SystemShellResolver;
pub use types::{
    MAX_TERMINAL_SHELL_PATH_CHARS, ResolvedShell, ShellFlavor, TerminalShell, TerminalShellError,
};
