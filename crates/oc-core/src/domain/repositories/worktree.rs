//! Worktree 注册表仓储接口。

use super::{RepoFuture, StoreError};
use crate::harness::worktree::{WorktreeRecord, WorktreeSaveOutcome, WorktreeStatus};

/// Worktree 持久化端口（s18）。
pub trait WorktreeRepository: Send + Sync {
    /// 保存记录：新建或重新激活已移除的同名记录；活跃/保留重复返回 `Duplicate`。
    fn save(
        &self,
        record: WorktreeRecord,
    ) -> RepoFuture<'_, Result<WorktreeSaveOutcome, StoreError>>;
    /// 按仓库根与名称读取记录（包含已移除记录）。
    fn get(
        &self,
        repo_root: &str,
        name: &str,
    ) -> RepoFuture<'_, Result<Option<WorktreeRecord>, StoreError>>;
    /// 按任务查找仍可用的 worktree 记录（active/kept）。
    fn get_by_task(
        &self,
        task_id: &str,
    ) -> RepoFuture<'_, Result<Option<WorktreeRecord>, StoreError>>;
    /// 列出仓库根下全部记录（按创建顺序）。
    fn list(&self, repo_root: &str) -> RepoFuture<'_, Result<Vec<WorktreeRecord>, StoreError>>;
    /// 判断路径是否仍被任一顶层会话的 worktree 绑定引用。
    fn is_path_referenced(&self, path: &str) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 更新记录状态并返回更新后的记录。
    fn update_status(
        &self,
        id: &str,
        status: WorktreeStatus,
    ) -> RepoFuture<'_, Result<Option<WorktreeRecord>, StoreError>>;
}
