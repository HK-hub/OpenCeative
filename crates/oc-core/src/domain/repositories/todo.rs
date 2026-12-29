//! 会话待办清单仓储端口。

use oc_protocol::TodoItem;

use crate::domain::error::StoreError;

use super::RepoFuture;

/// 会话级待办清单端口；`replace` 必须在同一事务内替换清单并追加事件。
pub trait SessionTodoRepository: Send + Sync {
    /// 整体替换指定会话的待办清单。
    fn replace(
        &self,
        session_id: &str,
        items: Vec<TodoItem>,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 按写入顺序读取指定会话的待办清单。
    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<TodoItem>, StoreError>>;
}
