//! 记忆读写错误。

/// 记忆操作的稳定错误分类。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MemoryError {
    /// 正文为空或仅含空白。
    #[error("记忆内容不能为空")]
    EmptyContent,
    /// 正文超过配置的长度上限。
    #[error("记忆内容过长：{actual} 字符，上限 {limit}")]
    ContentTooLong {
        /// 实际长度（字符数）。
        actual: usize,
        /// 配置上限（字符数）。
        limit: usize,
    },
    /// 重要性取值越界。
    #[error("重要性必须在 1..=5 之间，实际为 {0}")]
    InvalidImportance(u8),
    /// 作用域或类型等枚举取值不被支持。
    #[error("不支持的记忆取值：{0}")]
    UnsupportedValue(String),
    /// 存储层错误（数据库/IO）。
    #[error("记忆存储错误：{0}")]
    Store(String),
    /// Embedding 配置、请求或响应错误。
    #[error("记忆语义检索错误：{0}")]
    Embedding(String),
}
