//! 多根工作区目录校验错误。

/// 附加工作目录或主工作目录的规范化错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceDirError {
    /// 附加目录数量超过上限。
    #[error("附加工作目录数量不能超过 {max} 个")]
    TooMany {
        /// 最大允许数量。
        max: usize,
    },
    /// 目录文本为空。
    #[error("工作目录不能为空")]
    Empty,
    /// 目录不存在或不可访问。
    #[error("工作目录不存在或不可访问：{0}")]
    NotAccessible(String),
    /// 路径存在但不是目录。
    #[error("工作目录不是目录：{0}")]
    NotDirectory(String),
    /// 文件系统规范化失败。
    #[error("规范化工作目录失败：{0}")]
    Io(String),
}
