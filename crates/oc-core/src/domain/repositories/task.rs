//! 任务板仓储接口：CRUD、认领、CAS 状态流转、owner 释放与 worktree 绑定。

use super::{RepoFuture, StoreError};
use crate::harness::tasks::{
    TaskBindOutcome, TaskBindWorktreeRequest, TaskClaimOutcome, TaskClaimRequest, TaskDraft,
    TaskItem, TaskStatusOutcome, TaskUpdateRequest,
};

/// 会话任务仓储接口（s12/s17）。
pub trait TaskRepository: Send + Sync {
    /// 在会话内创建任务（初始状态 `pending`）。
    fn create(
        &self,
        session_id: &str,
        draft: TaskDraft,
    ) -> RepoFuture<'_, Result<TaskItem, StoreError>>;
    /// 读取会话内单个任务。
    fn get(
        &self,
        session_id: &str,
        id: &str,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>>;
    /// 列出会话全部任务（按创建顺序）。
    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<TaskItem>, StoreError>>;
    /// 删除会话内的一条任务；不存在返回 `false`，仍被依赖时拒绝。
    fn delete(&self, session_id: &str, id: &str) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 原子认领指定任务或扫描下一个可认领任务（事务内校验 owner/依赖/单活跃任务）。
    fn claim(
        &self,
        request: TaskClaimRequest,
    ) -> RepoFuture<'_, Result<TaskClaimOutcome, StoreError>>;
    /// 按 `expected_revision` 做 CAS 状态流转（owner/lead 权限、依赖与状态机校验）。
    fn update_status(
        &self,
        request: TaskUpdateRequest,
    ) -> RepoFuture<'_, Result<TaskStatusOutcome, StoreError>>;
    /// 释放某 owner 名下未完成任务，返回释放数量（worker 退出清理）。
    fn release_owned_by(
        &self,
        board_session_id: &str,
        owner_session_id: &str,
    ) -> RepoFuture<'_, Result<u64, StoreError>>;
    /// 把 `pending` 任务绑定到 worktree（不改变状态，revision +1）。
    fn bind_worktree(
        &self,
        request: TaskBindWorktreeRequest,
    ) -> RepoFuture<'_, Result<TaskBindOutcome, StoreError>>;
    /// 若任务仍为 `pending` 且绑定指定 worktree，则清空绑定（revision +1）。
    fn clear_worktree_if_pending(
        &self,
        board_session_id: &str,
        task_id: &str,
        worktree_name: &str,
    ) -> RepoFuture<'_, Result<Option<TaskItem>, StoreError>>;
}
