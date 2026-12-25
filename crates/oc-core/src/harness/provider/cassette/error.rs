//! Cassette 错误类型与稳定诊断。

/// Cassette 标识、存储、版本或回放错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CassetteError {
    /// Cassette 标识包含非法字符或为空。
    #[error("cassette 标识无效：{0}")]
    InvalidId(String),
    /// 文件或存储 IO 失败。
    #[error("cassette 存储 IO 失败：{0}")]
    Io(String),
    /// JSON 序列化或解析失败。
    #[error("cassette JSON 无效：{0}")]
    Json(String),
    /// Cassette 版本不受支持。
    #[error("不支持的 cassette 版本：{found}（仅支持 {supported}）")]
    UnsupportedVersion {
        /// 文件内版本。
        found: u32,
        /// 当前支持版本。
        supported: u32,
    },
    /// 文件内容与请求的 Cassette 标识不一致。
    #[error("cassette 标识不匹配：期望 {expected}，实际 {actual}")]
    IdMismatch {
        /// 请求加载的标识。
        expected: String,
        /// 文件内标识。
        actual: String,
    },
    /// 没有可消费的交互。
    #[error("cassette {0} 没有剩余交互")]
    Exhausted(String),
    /// 指定 Cassette 不存在。
    #[error("cassette 不存在：{0}")]
    NotFound(String),
    /// 请求与下一条录制不匹配。
    #[error(
        "cassette {id} 第 {index} 条请求不匹配：期望模型 {expected_model}，实际 {actual_model}"
    )]
    RequestMismatch {
        /// Cassette 标识。
        id: String,
        /// 交互序号（从 0 开始）。
        index: usize,
        /// 录制时的模型。
        expected_model: String,
        /// 实际请求的模型。
        actual_model: String,
    },
    /// 回放结束后仍有未消费交互。
    #[error("cassette 仍有 {0} 条交互未消费")]
    Unplayed(usize),
}
