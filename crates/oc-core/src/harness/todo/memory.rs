//! 内存会话待办适配器：用于独立工具装配与确定性测试。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use oc_protocol::TodoItem;

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, SessionTodoRepository};

/// 进程内会话待办实现；不保证跨重启持久化。
#[derive(Clone, Default)]
pub struct InMemorySessionTodoRepository {
    entries: Arc<Mutex<BTreeMap<String, Vec<TodoItem>>>>,
}

impl InMemorySessionTodoRepository {
    /// 创建空的内存待办仓储。
    pub fn new() -> Self {
        Self::default()
    }
}

impl SessionTodoRepository for InMemorySessionTodoRepository {
    fn replace(
        &self,
        session_id: &str,
        items: Vec<TodoItem>,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let entries = Arc::clone(&self.entries);
        let session_id = session_id.to_owned();
        Box::pin(async move {
            entries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(session_id, items);
            Ok(())
        })
    }

    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<TodoItem>, StoreError>> {
        let entries = Arc::clone(&self.entries);
        let session_id = session_id.to_owned();
        Box::pin(async move {
            Ok(entries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&session_id)
                .cloned()
                .unwrap_or_default())
        })
    }
}
