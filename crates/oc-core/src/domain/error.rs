//! 持久化领域错误。

/// 存储层错误；错误消息不得包含凭据或完整事件载荷。
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// ORM/SQLx 执行或约束错误。
    #[error("数据库错误：{0}")]
    Database(String),
    /// JSON 序列化或反序列化错误。
    #[error("JSON 序列化错误：{0}")]
    Json(#[from] serde_json::Error),
    /// 文件系统或数据库连接失败。
    #[error("存储 I/O 错误：{0}")]
    Io(#[from] std::io::Error),
    /// 存储暂不可用。
    #[error("存储不可用：{0}")]
    Unavailable(String),
    /// 项目路径不存在。
    #[error("项目路径不存在：{0}")]
    ProjectPathNotFound(String),
    /// 项目路径存在但不是目录。
    #[error("项目路径不是目录：{0}")]
    ProjectPathNotDirectory(String),
    /// 项目 ID 不存在。
    #[error("项目不存在：{0}")]
    ProjectNotFound(String),
    /// 会话 ID 不存在。
    #[error("会话不存在：{0}")]
    SessionNotFound(String),
    /// controller 移交参数无效。
    #[error("controller 移交无效：{0}")]
    InvalidControllerTransfer(&'static str),
    /// 运行快照格式版本不受支持。
    #[error("不支持的运行快照版本：{found}（当前支持 {supported}）")]
    UnsupportedSnapshotVersion {
        /// 数据中记录的版本。
        found: u32,
        /// 当前代码支持的版本。
        supported: u32,
    },
    /// 记录不存在或已被并发修改。
    #[error("记录不存在或已失效：{0}")]
    NotFound(String),
    /// 校验失败（例如枚举字段非法）。
    #[error("存储数据无效：{0}")]
    InvalidData(String),
    /// 事务单元已结束（提交或回滚），禁止继续使用事务作用域仓储。
    #[error("事务单元已结束，禁止继续使用事务作用域仓储")]
    TransactionClosed,
    /// 事务作用域内禁止再次开启新的事务单元。
    #[error("不支持嵌套事务单元：事务作用域内禁止再次 begin")]
    NestedUnitOfWork,
    /// 事件投影收到跳号事件，必须从事件日志重建。
    #[error("投影事件序号不连续：期望 {expected}，实际 {found}")]
    ProjectionSequence {
        /// 期望的下一个事件序号。
        expected: u64,
        /// 实际收到的事件序号。
        found: u64,
    },
    /// 运行时租约被其他进程持有。
    #[error("运行时租约 {name} 被 {owner_id} 持有")]
    LeaseConflict {
        /// 租约名称。
        name: String,
        /// 当前持有者标识。
        owner_id: String,
    },
}
