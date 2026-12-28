//! 共享任务板适配：把 teammate 的工具调用重定向到 lead 会话的任务板。

use std::sync::Arc;

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, TaskRepository};
use crate::harness::tasks::{TaskDraft, TaskItem, TaskStatus};

/// 以固定 `board_session_id` 转发全部任务操作的任务仓储视图。
pub(crate) struct BoardScopedTaskRepository {
    inner: Arc<dyn TaskRepository>,
    board_session_id: String,
}

impl BoardScopedTaskRepository {
    /// 绑定到 lead 会话的任务板。
    pub(crate) fn new(inner: Arc<dyn TaskRepository>, board_session_id: String) -> Self {
        Self {
            inner,
            board_session_id,
        }
    }
}

impl TaskRepository for BoardScopedTaskRepository {
    fn create(
        &self,
        _session_id: &str,
        draft: TaskDraft,
    ) -> RepoFuture<'_, Result<TaskItem, StoreError>> {
        self.inner.create(&self.board_session_id, draft)
    }

    fn get(
        &self,
        _session_id: &str,
        id: &str,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>> {
        self.inner.get(&self.board_session_id, id)
    }

    fn list(&self, _session_id: &str) -> RepoFuture<'_, Result<Vec<TaskItem>, StoreError>> {
        self.inner.list(&self.board_session_id)
    }

    fn update_status(
        &self,
        _session_id: &str,
        id: &str,
        status: TaskStatus,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>> {
        self.inner.update_status(&self.board_session_id, id, status)
    }
}
