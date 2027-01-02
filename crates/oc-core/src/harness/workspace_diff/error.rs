//! 工作区 Git 差异查询错误类型。

use thiserror::Error;

/// 工作区 Git 差异查询失败原因。
#[derive(Debug, Error)]
pub enum WorkspaceDiffError {
    /// 会话工作目录不在 Git 仓库内。
    #[error("不是 Git 仓库：{0}")]
    NotGitRepository(String),
    /// 请求路径非法（绝对路径或包含 `..` 逃逸）。
    #[error("非法路径：{0}")]
    InvalidPath(String),
    /// Git 命令执行失败、超时或输出无法解码。
    #[error("Git 命令失败：{0}")]
    Git(String),
}
