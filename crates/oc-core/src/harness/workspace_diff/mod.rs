//! 工作区 Git 差异查询：为客户端 `/diff` 提供只读统一 diff。
//!
//! 安全基线对齐 Codex `get_git_diff.rs`：固定安全参数（不用外部 diff driver、
//! 禁用 textconv 与子模块递归差异）、禁交互与禁网络环境变量、显式超时与输出上限。
//! 本模块只读工作区，不写索引、不改分支、不执行 hooks。

mod error;
mod git;
mod path;
mod ports;

pub use error::WorkspaceDiffError;
pub use git::GitCliWorkspaceDiffer;
pub use path::validate_path_filter;
pub use ports::{WorkspaceDiffFuture, WorkspaceDiffOutput, WorkspaceDiffRequest, WorkspaceDiffer};

/// 单次 `workspace.git_diff` 返回 diff 文本的默认字节上限。
///
/// 超出后截断到 UTF-8 字符边界并设置 `truncated=true`，避免超大生成文件
/// 通过 RPC/IPC 拖垮客户端与 Core。
pub const MAX_GIT_DIFF_BYTES: usize = 512 * 1024;
