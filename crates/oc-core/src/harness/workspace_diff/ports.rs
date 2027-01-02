//! 工作区 Git 差异查询端口与 DTO。

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use super::error::WorkspaceDiffError;

/// 工作区差异查询异步 future。
pub type WorkspaceDiffFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 一次只读 Git 差异查询请求。
#[derive(Debug, Clone)]
pub struct WorkspaceDiffRequest {
    /// 会话工作目录（Git 命令执行入口）。
    pub cwd: PathBuf,
    /// 可选路径过滤（相对工作目录；不允许绝对路径与 `..`）。
    pub path: Option<String>,
    /// 单次 Git 命令超时（毫秒），来自 `tools.command_timeout_ms`。
    pub timeout_ms: u64,
    /// diff 文本最大字节数；超出后截断并标记 `truncated`。
    pub max_bytes: usize,
}

/// 一次只读 Git 差异查询结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDiffOutput {
    /// 仓库根目录绝对路径。
    pub root: String,
    /// 已暂存改动（index 相对 `HEAD` 或空树）的统一 diff 文本。
    pub staged: String,
    /// 未暂存改动（工作区相对 index）的统一 diff 文本。
    pub unstaged: String,
    /// 未跟踪文件（相对仓库根，`/` 分隔，升序）。
    pub untracked: Vec<String>,
    /// `staged` 或 `unstaged` 是否因超过 `max_bytes` 被截断。
    pub truncated: bool,
}

/// 工作区 Git 差异查询端口；默认实现为 [`super::GitCliWorkspaceDiffer`]。
pub trait WorkspaceDiffer: Send + Sync {
    /// 执行一次只读差异查询；实现必须禁用交互与外部 diff driver。
    fn diff<'a>(
        &'a self,
        request: WorkspaceDiffRequest,
    ) -> WorkspaceDiffFuture<'a, Result<WorkspaceDiffOutput, WorkspaceDiffError>>;
}
