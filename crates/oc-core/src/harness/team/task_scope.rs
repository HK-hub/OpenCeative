//! 共享任务板适配：把 teammate 的工具调用重定向到 lead 会话任务板并注入 actor 身份。

use std::sync::Arc;

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, TaskRepository};
use crate::harness::tasks::{
    TaskBindOutcome, TaskBindWorktreeRequest, TaskClaimOutcome, TaskClaimRequest, TaskDraft,
    TaskItem, TaskOwner, TaskStatusOutcome, TaskUpdateRequest,
};

/// 以固定 `board_session_id` 与 `actor` 转发全部任务操作的仓储视图。
pub(crate) struct BoardScopedTaskRepository {
    inner: Arc<dyn TaskRepository>,
    board_session_id: String,
    actor: TaskOwner,
}

impl BoardScopedTaskRepository {
    /// 绑定到 lead 会话任务板，并以 teammate 身份执行认领与状态更新。
    pub(crate) fn new(
        inner: Arc<dyn TaskRepository>,
        board_session_id: String,
        actor: TaskOwner,
    ) -> Self {
        Self {
            inner,
            board_session_id,
            actor,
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

    fn delete(&self, _session_id: &str, id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        self.inner.delete(&self.board_session_id, id)
    }

    fn claim(
        &self,
        mut request: TaskClaimRequest,
    ) -> RepoFuture<'_, Result<TaskClaimOutcome, StoreError>> {
        request.board_session_id = self.board_session_id.clone();
        request.owner = self.actor.clone();
        self.inner.claim(request)
    }

    fn update_status(
        &self,
        mut request: TaskUpdateRequest,
    ) -> RepoFuture<'_, Result<TaskStatusOutcome, StoreError>> {
        request.board_session_id = self.board_session_id.clone();
        request.actor = self.actor.clone();
        self.inner.update_status(request)
    }

    fn release_owned_by(
        &self,
        _board_session_id: &str,
        _owner_session_id: &str,
    ) -> RepoFuture<'_, Result<u64, StoreError>> {
        self.inner
            .release_owned_by(&self.board_session_id, &self.actor.session_id)
    }

    fn bind_worktree(
        &self,
        mut request: TaskBindWorktreeRequest,
    ) -> RepoFuture<'_, Result<TaskBindOutcome, StoreError>> {
        request.board_session_id = self.board_session_id.clone();
        self.inner.bind_worktree(request)
    }

    fn clear_worktree_if_pending(
        &self,
        _board_session_id: &str,
        task_id: &str,
        worktree_name: &str,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>> {
        self.inner
            .clear_worktree_if_pending(&self.board_session_id, task_id, worktree_name)
    }
}
