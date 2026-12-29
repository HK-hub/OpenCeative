//! 后台任务错误。

/// 后台任务操作错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackgroundError {
    /// 可执行文件为空。
    #[error("后台任务缺少可执行文件")]
    EmptyProgram,
    /// 达到并发上限。
    #[error("后台任务并发已达上限（{0}）")]
    ConcurrencyLimit(usize),
    /// 启动失败。
    #[error("后台任务启动失败：{0}")]
    Spawn(String),
    /// 持久化失败。
    #[error("后台任务持久化失败：{0}")]
    Store(String),
}
