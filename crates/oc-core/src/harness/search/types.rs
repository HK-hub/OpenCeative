//! 搜索端口、请求/结果 DTO 与错误类型。

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use crate::harness::execution::CancelToken;

/// 搜索异步结果类型。
pub type SearchFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 搜索错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    /// 正则或字面模式非法。
    #[error("非法的搜索模式：{0}")]
    InvalidPattern(String),
    /// glob 模式非法。
    #[error("非法的 glob 模式：{0}")]
    InvalidGlob(String),
    /// 未知文件类型。
    #[error("未知的搜索文件类型：{0}")]
    InvalidFileType(String),
    /// 搜索路径不存在。
    #[error("搜索路径不存在：{0}")]
    NotFound(String),
    /// 搜索路径既不是文件也不是目录。
    #[error("搜索路径不是文件或目录：{0}")]
    NotFileOrDir(String),
    /// 搜索被取消。
    #[error("搜索已取消")]
    Cancelled,
    /// 文件系统或任务执行失败。
    #[error("搜索失败：{0}")]
    Io(String),
}

/// 内容检索请求；`root` 必须已由调用方限制在工作区内。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepRequest {
    /// 搜索根目录或单个文件。
    pub root: PathBuf,
    /// 正则或字面模式。
    pub pattern: String,
    /// 是否按字面字符串匹配。
    pub literal: bool,
    /// 是否启用跨行正则匹配。
    pub multiline: bool,
    /// 可选 ripgrep 文件类型（如 `rust`、`py`）。
    pub file_type: Option<String>,
    /// 是否区分大小写。
    pub case_sensitive: bool,
    /// 可选 include/exclude glob 过滤（ripgrep `--glob` 语义）。
    pub glob: Option<String>,
    /// 匹配前上下文行数。
    pub before_context: usize,
    /// 匹配后上下文行数。
    pub after_context: usize,
    /// 返回行数上限（匹配行与上下文行合计）。
    pub limit: usize,
    /// 是否包含隐藏文件（`.git` 始终跳过，忽略文件始终生效）。
    pub include_hidden: bool,
}

/// 单行内容检索结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepLine {
    /// 相对搜索根目录的 POSIX 风格路径。
    pub path: String,
    /// 行号（从 1 开始）。
    pub line_number: u64,
    /// 行文本（不含行尾换行，超长会截断）。
    pub text: String,
    /// 是否为匹配行；`false` 表示上下文行。
    pub is_match: bool,
}

/// 内容检索结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepResult {
    /// 按路径与行号稳定排序后的匹配/上下文行。
    pub lines: Vec<GrepLine>,
    /// 是否因行数上限提前截断。
    pub truncated: bool,
}

/// 文件 glob 请求；`root` 必须已由调用方限制在工作区内。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobRequest {
    /// 搜索目录。
    pub root: PathBuf,
    /// glob 模式（ripgrep/gitignore 语义）。
    pub pattern: String,
    /// 是否包含隐藏文件。
    pub include_hidden: bool,
    /// 返回文件数上限。
    pub limit: usize,
}

/// 文件 glob 结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobResult {
    /// 按字典序排序的相对 POSIX 路径。
    pub paths: Vec<String>,
    /// 是否因数量上限提前截断。
    pub truncated: bool,
}

/// 工作区搜索端口。
///
/// 默认实现 [`super::RipgrepSearch`] 复用 ripgrep 引擎；工具层只依赖该 trait，
/// 后续可在不改工具的前提下替换为 bundled `rg` CLI 后端或测试替身。
pub trait SearchBackend: Send + Sync {
    /// 检索文件内容。
    fn grep(
        &self,
        request: GrepRequest,
        cancel: CancelToken,
    ) -> SearchFuture<'_, Result<GrepResult, SearchError>>;
    /// 按 glob 检索文件路径。
    fn glob(
        &self,
        request: GlobRequest,
        cancel: CancelToken,
    ) -> SearchFuture<'_, Result<GlobResult, SearchError>>;
}
