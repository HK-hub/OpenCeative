//! 事件投影适配器：把领域纯折叠规则应用到 SQLite 检查点存储。

mod session_summary;

pub(crate) use session_summary::SqliteSessionSummaryProjection;
